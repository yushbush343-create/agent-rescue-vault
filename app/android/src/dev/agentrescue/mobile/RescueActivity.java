package dev.agentrescue.mobile;

import android.app.Activity;
import android.content.Intent;
import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.CancellationSignal;
import android.os.Looper;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import java.io.InputStream;
import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import android.animation.ValueAnimator;
import android.graphics.Insets;
import android.os.Build;
import android.view.accessibility.AccessibilityManager;
import android.view.inputmethod.EditorInfo;
import android.view.animation.PathInterpolator;
import android.text.TextUtils;
import java.util.ArrayList;
import android.os.Bundle;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Rect;
import android.graphics.PixelFormat;
import android.graphics.ColorFilter;
import android.graphics.drawable.Drawable;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.content.res.ColorStateList;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.text.InputType;
import android.text.InputFilter;
import android.text.Spanned;
import android.text.SpannableString;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.text.style.RelativeSizeSpan;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/** Android lifecycle, concrete native widgets and callback bridge only.
 * All screen selection, state, validation and domain operations live in Rust.
 */
public final class RescueActivity extends Activity {
    static { System.loadLibrary("rescue_android"); }
    private native long nativeCreate(String privatePath, boolean systemDark);
    private native void nativeAction(long session, int action, String value);
    private native void nativeConfiguration(long session, boolean systemDark);
    private native void nativeDestroy(long session);
    private native boolean nativeBack(long session);
    private native void nativeResume(long session);
    private native String nativeApprovedMarkdown(long session);
    private native void nativeExportResult(long session,int status);
    private final MarkdownExportPolicy markdownExport=new MarkdownExportPolicy();
    private boolean exportPicking,exportWriting;
    private void reportExport(long owner,int status) {
        if(owner!=0 && session==owner && !isDestroyed()) nativeExportResult(owner,status);
    }
    private void beginMarkdownExport(String filename) {
        if(exportPicking||exportWriting||importPicking||importReading||session==0)return;
        final long owner=session;
        if(networkWorkPending()||MarkdownExportPolicy.writeBusy()){
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportExport(owner,2);}});
            return;
        }
        MarkdownExportPolicy.Ticket ticket=markdownExport.begin(owner,filename);
        if(ticket==null){
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportExport(owner,2);}});
            return;
        }
        Intent save=new Intent(Intent.ACTION_CREATE_DOCUMENT);
        save.addCategory(Intent.CATEGORY_OPENABLE);
        save.setType("text/markdown");
        save.putExtra(Intent.EXTRA_TITLE,filename);
        save.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        exportPicking=true;
        try { startActivityForResult(save,ticket.request); }
        catch(RuntimeException unavailable) {
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){finishMarkdownExport(ticket,2);}});
        }
    }
    @Override protected void onActivityResult(int request,int result,Intent data) {
        super.onActivityResult(request,result,data);
        if(RelayEnrollmentPolicy.isPickerRequest(request)){readRelayEnrollmentResult(request,result,data);return;}
        if(MarkdownExportPolicy.isExportRequest(request)){writeMarkdownResult(request,result,data);return;}
        if(VaultImportGate.isVaultRequest(request)){readVaultSourceResult(request,result,data);return;}
        if(request==IMPORT_MARKDOWN_REQUEST){if(!importGit&&!vaultImport.busy())readMarkdownResult(result,data);return;}
        if(request==IMPORT_GIT_INDEX_REQUEST){if(importGit&&!vaultImport.busy())readGitIndexResult(result,data);return;}
    }
    private void writeMarkdownResult(int request,int status,Intent data){
        MarkdownExportPolicy.Ticket ticket=markdownExport.claimPicker(session,request);
        if(ticket==null)return;
        exportPicking=false;
        if(status!=RESULT_OK){finishMarkdownExport(ticket,status==RESULT_CANCELED?0:2);return;}
        final Uri uri=data==null?null:data.getData();
        try{
            if(uri==null||!"content".equals(uri.getScheme())||uri.getAuthority()==null||uri.getAuthority().isEmpty()
                    ||(data.getFlags()&Intent.FLAG_GRANT_WRITE_URI_PERMISSION)==0
                    ||checkUriPermission(uri,android.os.Process.myPid(),android.os.Process.myUid(),
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION)!=android.content.pm.PackageManager.PERMISSION_GRANTED
                    ||(data.getClipData()!=null&&(data.getClipData().getItemCount()!=1
                    ||!uri.equals(data.getClipData().getItemAt(0).getUri())))){
                finishMarkdownExport(ticket,2);return;
            }
        }catch(RuntimeException invalid){finishMarkdownExport(ticket,2);return;}
        if(CheckoutWorkerPolicy.workerBusy()||!MarkdownExportPolicy.reserveWrite(ticket)){
            finishMarkdownExport(ticket,2);return;
        }
        final byte[] bytes;
        try {
            // Rust revalidates the explicit review and current source before
            // releasing the exact approved copy. Nothing is written otherwise.
            String approved=nativeApprovedMarkdown(ticket.owner);
            if(approved==null){
                MarkdownExportPolicy.releaseWrite(ticket);finishMarkdownExport(ticket,3);return;
            }
            bytes=MarkdownExportPolicy.exactBytes(approved,ticket.cap);
        } catch(java.io.IOException|RuntimeException invalid) {
            MarkdownExportPolicy.releaseWrite(ticket);finishMarkdownExport(ticket,2);return;
        }
        exportWriting=true;
        try{
            launchMarkdownWriter(new WeakReference<>(this),getApplicationContext().getContentResolver(),ticket,uri,bytes);
        }catch(RuntimeException unavailable){
            MarkdownExportPolicy.releaseWrite(ticket);finishMarkdownExport(ticket,2);
        }
    }
    private static void launchMarkdownWriter(WeakReference<RescueActivity> activity,
            android.content.ContentResolver resolver,MarkdownExportPolicy.Ticket ticket,Uri uri,byte[] bytes){
        new Thread(new Runnable(){public void run(){
            boolean success=false;
            try(OutputStream out=resolver.openOutputStream(uri,"wt")){
                if(out==null)throw new java.io.IOException("Document unavailable");
                out.write(bytes);
                out.flush();
                success=true;
            }catch(java.io.IOException|RuntimeException failed){
                // Failure, including close failure, may leave an empty or partial file.
                success=false;
            }finally{
                MarkdownExportPolicy.releaseWrite(ticket);
            }
            final int checked=success?1:2;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishMarkdownExport(ticket,checked);
            }});
        }},"agent-rescue-export").start();
    }
    private void finishMarkdownExport(MarkdownExportPolicy.Ticket ticket,int status){
        if(!markdownExport.isCurrent(ticket))return;
        boolean deliver=markdownExport.complete(ticket,session);
        exportPicking=false;exportWriting=false;
        if(deliver)reportExport(ticket.owner,status);
    }
    private native void nativeImportedMarkdown(long session,String text,int status);
    private static final int IMPORT_MARKDOWN_REQUEST=17307;
    private static final int MAX_IMPORT_MARKDOWN_BYTES=65536;
    private boolean importPicking,importReading,importGit,gitReading,remoteChecking;
    private native void nativeImportedGitIndex(long session,byte[] data,int status);
    private static final int IMPORT_GIT_INDEX_REQUEST=17308;
    private static final int MAX_GIT_INDEX_BYTES=2*1024*1024;
    private void reportGitIndex(long owner,byte[] bytes,int status){
        if(owner!=0&&session==owner&&!isDestroyed())nativeImportedGitIndex(owner,bytes,status);
    }
    private void beginGitIndexImport(){
        if(session==0)return;
        final long owner=session;
        if(importPicking||importReading||exportPicking||exportWriting||networkWorkPending()||MarkdownExportPolicy.writeBusy()){
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportGitIndex(owner,new byte[0],2);}});
            return;
        }
        Intent open=new Intent(Intent.ACTION_OPEN_DOCUMENT);
        open.addCategory(Intent.CATEGORY_OPENABLE);
        open.setType("*/*");
        open.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,false);
        importGit=true;
        importPicking=true;
        try {startActivityForResult(open,IMPORT_GIT_INDEX_REQUEST);}
        catch(RuntimeException unavailable){
            importPicking=false;
            importGit=false;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportGitIndex(owner,new byte[0],2);}});
        }
    }
    private void readGitIndexResult(int result,Intent data){
        if(!importPicking||!importGit)return;
        importPicking=false;
        importGit=false;
        final long owner=session;
        if(owner==0||isDestroyed())return;
        if(result!=RESULT_OK){reportGitIndex(owner,new byte[0],0);return;}
        final Uri uri=data==null?null:data.getData();
        if(uri==null||!"content".equals(uri.getScheme())){reportGitIndex(owner,new byte[0],2);return;}
        if(data.getClipData()!=null&&(data.getClipData().getItemCount()!=1||!uri.equals(data.getClipData().getItemAt(0).getUri()))){reportGitIndex(owner,new byte[0],2);return;}
        final android.content.ContentResolver resolver=getApplicationContext().getContentResolver();
        final Object readAttempt=new Object();
        if(CheckoutWorkerPolicy.workerBusy()||!PublicTreeGate.reserveNetwork(readAttempt)){
            reportGitIndex(owner,new byte[0],2);return;
        }
        importReading=true;
        gitReading=true;
        try {new Thread(new Runnable(){public void run(){
            byte[] bytes;
            try(InputStream source=resolver.openInputStream(uri)){
                if(source==null)throw new java.io.IOException("Document unavailable");
                ByteArrayOutputStream buffer=new ByteArrayOutputStream();
                byte[] chunk=new byte[4096];
                for(int count;(count=source.read(chunk))!=-1;){
                    if(count<=0||count>MAX_GIT_INDEX_BYTES-buffer.size())throw new java.io.IOException("Invalid index size");
                    buffer.write(chunk,0,count);
                }
                bytes=buffer.toByteArray();
            } catch(java.io.IOException|RuntimeException failed){
                new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){importReading=false;gitReading=false;reportGitIndex(owner,new byte[0],2);}});
                return;
            } finally {PublicTreeGate.releaseNetwork(readAttempt);}
            final byte[] checked=bytes;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){importReading=false;gitReading=false;reportGitIndex(owner,checked,1);}});
        }},"agent-rescue-git-inspect").start();}
        catch(RuntimeException|OutOfMemoryError unavailable){PublicTreeGate.releaseNetwork(readAttempt);importReading=false;gitReading=false;reportGitIndex(owner,new byte[0],2);}
    }
    private void reportImport(long owner,String text,int status){
        if(owner!=0&&session==owner&&!isDestroyed())nativeImportedMarkdown(owner,text,status);
    }
    private void beginMarkdownImport(){
        if(session==0)return;
        final long owner=session;
        if(importPicking||importReading||exportPicking||exportWriting||networkWorkPending()||MarkdownExportPolicy.writeBusy()){
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportImport(owner,"",2);}});
            return;
        }
        Intent open=new Intent(Intent.ACTION_OPEN_DOCUMENT);
        open.addCategory(Intent.CATEGORY_OPENABLE);
        open.setType("text/*");
        open.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,false);
        importPicking=true;
        try {startActivityForResult(open,IMPORT_MARKDOWN_REQUEST);}
        catch(RuntimeException unavailable){
            importPicking=false;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){reportImport(owner,"",2);}});
        }
    }
    private void readMarkdownResult(int result,Intent data){
        if(!importPicking)return;
        importPicking=false;
        final long owner=session;
        if(owner==0||isDestroyed())return;
        if(result!=RESULT_OK){reportImport(owner,"",0);return;}
        final Uri uri=data==null?null:data.getData();
        if(uri==null||!"content".equals(uri.getScheme())){reportImport(owner,"",2);return;}
        if(data.getClipData()!=null && (data.getClipData().getItemCount()!=1 || !uri.equals(data.getClipData().getItemAt(0).getUri()))){reportImport(owner,"",2);return;}
        final android.content.ContentResolver resolver=getApplicationContext().getContentResolver();
        final Object readAttempt=new Object();
        if(CheckoutWorkerPolicy.workerBusy()||!PublicTreeGate.reserveNetwork(readAttempt)){
            reportImport(owner,"",2);return;
        }
        importReading=true;
        try {new Thread(new Runnable(){public void run(){
            final String markdown;
            try(InputStream source=resolver.openInputStream(uri)){
                if(source==null)throw new java.io.IOException("Document unavailable");
                ByteArrayOutputStream buffer=new ByteArrayOutputStream();
                byte[] chunk=new byte[4096];
                for(int count;(count=source.read(chunk))!=-1;){
                    if(count<=0||count>MAX_IMPORT_MARKDOWN_BYTES-buffer.size())throw new java.io.IOException("Invalid document size");
                    buffer.write(chunk,0,count);
                }
                if(buffer.size()==0)throw new java.io.IOException("Empty document");
                markdown=StandardCharsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT).onUnmappableCharacter(CodingErrorAction.REPORT).decode(ByteBuffer.wrap(buffer.toByteArray())).toString();
            } catch(java.io.IOException|RuntimeException failed){
                new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){importReading=false;reportImport(owner,"",2);}});
                return;
            } finally {PublicTreeGate.releaseNetwork(readAttempt);}
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){importReading=false;reportImport(owner,markdown,1);}});
        }},"agent-rescue-import").start();}
        catch(RuntimeException|OutOfMemoryError unavailable){PublicTreeGate.releaseNetwork(readAttempt);importReading=false;reportImport(owner,"",2);}
    }
    // Only a user-selected, read-only SAF tree is traversed. The original
    // URI and provider identifiers never enter saved Activity state.
    private native void nativeImportedVaultSource(long session,String authority,String rootId,
            String documentId,String path,String markdown,int status);
    private final VaultImportGate vaultImport = new VaultImportGate();
    private CancellationSignal vaultCancellation;
    // A stalled provider can ignore cancellation. Do not accumulate workers
    // over repeated selections or Activity recreation in the same process.
    private static final AtomicBoolean vaultWorkerBusy = new AtomicBoolean(false);
    private static final AtomicBoolean vaultCancelBusy = new AtomicBoolean(false);

    private void reportVaultSource(long owner,VaultTreePolicy.Result result,int status) {
        if(owner==0||session!=owner||isDestroyed())return;
        if(status==1&&result!=null) {
            nativeImportedVaultSource(owner,result.authority,result.rootId,result.documentId,
                    result.path,result.markdown,1);
        } else {
            nativeImportedVaultSource(owner,"","","","","",status==0?0:2);
        }
    }

    private void beginVaultSourceImport(String relativePath) {
        final long owner=session;
        if(owner==0||isDestroyed())return;
        final Object attempt=vaultImport.newAttempt();
        if(importPicking||importReading||exportPicking||exportWriting||vaultImport.busy()
                ||vaultWorkerBusy.get()||networkWorkPending()||MarkdownExportPolicy.writeBusy()) {
            postVaultLaunchFailure(owner,attempt);
            return;
        }
        try { VaultTreePolicy.validateRelativePath(relativePath); }
        catch(java.io.IOException invalid) {
            postVaultLaunchFailure(owner,attempt);
            return;
        }
        VaultImportGate.Ticket ticket=vaultImport.begin(owner,relativePath,attempt);
        if(ticket==null) {
            postVaultLaunchFailure(owner,attempt);
            return;
        }
        Intent open=new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        open.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        importPicking=true;
        try {startActivityForResult(open,ticket.request);}
        catch(RuntimeException unavailable) {
            // Do not re-enter Rust synchronously from a native-launched picker.
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){finishVaultSource(ticket,null,2);}});
        }
    }

    private void postVaultLaunchFailure(long owner,Object attempt) {
        new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
            if(vaultImport.isLatestAttempt(attempt))reportVaultSource(owner,null,2);
        }});
    }

    private void readVaultSourceResult(int request,int status,Intent data) {
        VaultImportGate.Ticket ticket=vaultImport.claimPicker(session,request);
        if(ticket==null)return;
        importPicking=false;
        if(ticket.discarded()||isDestroyed()||session==0) {
            finishVaultSource(ticket,null,0);return;
        }
        if(status!=RESULT_OK) {
            finishVaultSource(ticket,null,status==RESULT_CANCELED?0:2);return;
        }
        if(data==null||CheckoutWorkerPolicy.workerBusy()||!vaultWorkerBusy.compareAndSet(false,true)) {
            finishVaultSource(ticket,null,2);return;
        }
        importReading=true;
        vaultCancellation=new CancellationSignal();
        try {
            launchVaultWorker(new WeakReference<>(this),getApplicationContext(),ticket,data,vaultCancellation);
        } catch(RuntimeException unavailable) {
            vaultWorkerBusy.set(false);
            finishVaultSource(ticket,null,2);
        }
    }

    private static void launchVaultWorker(WeakReference<RescueActivity> activity,Context context,
            VaultImportGate.Ticket ticket,Intent selected,CancellationSignal signal) {
        new Thread(new Runnable(){public void run(){
            VaultTreePolicy.Result result=null;
            try {result=SafVaultReader.read(context,selected,ticket.path,signal);}
            catch(java.io.IOException|RuntimeException unavailable) {
                // Never log provider names, URI, paths or note contents.
            } finally {
                vaultWorkerBusy.set(false);
            }
            final VaultTreePolicy.Result checked=result;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishVaultSource(ticket,checked,checked==null?2:1);
            }});
        }},"agent-rescue-vault-read").start();
    }

    private void finishVaultSource(VaultImportGate.Ticket ticket,VaultTreePolicy.Result result,int status) {
        if(!vaultImport.isCurrent(ticket))return;
        boolean deliver=vaultImport.complete(ticket,session);
        importPicking=false;
        importReading=false;
        vaultCancellation=null;
        if(deliver)reportVaultSource(ticket.owner,result,status);
    }

    // Called by Rust after its pending selection was discarded. Suppress all
    // delivery immediately, but retain the lock until real I/O/picker completion.
    private void cancelVaultSourceImport() {
        if(!vaultImport.discard())return;
        CancellationSignal signal=vaultCancellation;
        if(signal!=null&&vaultCancelBusy.compareAndSet(false,true)) {
            // A binder cancellation may itself block; never do it on the UI thread
            // and never accumulate stalled cancellation threads.
            try {new Thread(new Runnable(){public void run(){
                try {signal.cancel();}catch(RuntimeException ignored){}
                finally {vaultCancelBusy.set(false);}
            }},"agent-rescue-vault-cancel").start();}
            catch(RuntimeException unavailable) {vaultCancelBusy.set(false);}
        }
    }

    // Opt-in public metadata picker and two distinct ephemeral field stages.
    private native void nativeImportedRelayEnrollment(long session,long request,byte[] metadata,int status);
    private native void nativeSubmitRelayFingerprint(long session,long request,byte[] fingerprint);
    private native void nativeSubmitRelayCode(long session,long request,byte[] code);
    private final RelayEnrollmentPolicy relayEnrollment=new RelayEnrollmentPolicy();
    private long lastRelayRequest,relayLifecycleEpoch;
    private CancellationSignal relayCancellation;
    private static final AtomicBoolean relayCancelBusy=new AtomicBoolean(false);
    private RelayEnrollmentPolicy.FieldTicket relayFieldTicket;
    private SecurePairingField relayField;
    private LinearLayout relayFieldPanel;
    private RelayEnrollmentPolicy.Ticket pendingRelayTicket;
    private byte[] pendingRelayBytes;
    private int pendingRelayStatus;

    private boolean relayPickerScreen(){return "Choose backend enrollment metadata".equals(displayedTitle);}
    private boolean relayEnrollmentPending(long owner,long request){
        return RelayPairingBuildConfig.ENABLED&&owner==session&&request==lastRelayRequest
                &&owner>0&&request>0&&relayPickerScreen()&&!isDestroyed()
                &&(relayEnrollment.pending(owner,request)
                    ||RelayEnrollmentPolicy.exactResult(pendingRelayTicket,owner,request,true,true));
    }
    private void beginRelayEnrollmentImport(long requestId){
        if(!RelayPairingBuildConfig.ENABLED)return;
        final long owner=session;
        if(owner<=0||!authForeground||isDestroyed()||!relayPickerScreen()||requestId<=lastRelayRequest)return;
        lastRelayRequest=requestId;
        if(storageWorkPending()||networkWorkPending()){
            postRelayImportFailure(owner,requestId);return;
        }
        RelayEnrollmentPolicy.Ticket ticket=relayEnrollment.begin(owner,requestId);
        if(ticket==null){postRelayImportFailure(owner,requestId);return;}
        if(!PublicTreeGate.reserveNetwork(ticket)){
            relayEnrollment.complete(ticket,owner);postRelayImportFailure(owner,requestId);return;
        }
        Intent open=new Intent(Intent.ACTION_OPEN_DOCUMENT);
        open.addCategory(Intent.CATEGORY_OPENABLE);
        open.setType("application/json");
        open.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,false);
        open.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try{startActivityForResult(open,ticket.androidRequest);}
        catch(RuntimeException unavailable){
            relayEnrollment.complete(ticket,owner);
            PublicTreeGate.releaseNetwork(ticket);
            postRelayImportFailure(owner,requestId);
        }
    }
    private void postRelayImportFailure(long owner,long request){
        final long epoch=relayLifecycleEpoch;
        new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
            if(RelayPairingBuildConfig.ENABLED&&owner==session&&request==lastRelayRequest&&epoch==relayLifecycleEpoch
                    &&authForeground&&!isDestroyed()&&relayPickerScreen())
                nativeImportedRelayEnrollment(owner,request,new byte[0],2);
        }});
    }
    private void readRelayEnrollmentResult(int request,int result,Intent data){
        if(!RelayPairingBuildConfig.ENABLED)return;
        RelayEnrollmentPolicy.Ticket ticket=relayEnrollment.claim(session,request);
        if(ticket==null)return;
        if(ticket.discarded()||isDestroyed()||session==0){finishRelayEnrollment(ticket,null,0);return;}
        if(result!=RESULT_OK){finishRelayEnrollment(ticket,null,result==RESULT_CANCELED?0:2);return;}
        final Uri uri=data==null?null:data.getData();
        try{
            if(uri==null){finishRelayEnrollment(ticket,null,2);return;}
            android.content.ClipData clip=data.getClipData();
            int clipCount=clip==null?-1:clip.getItemCount();
            boolean clipMatches=clip!=null&&clipCount==1&&uri.equals(clip.getItemAt(0).getUri());
            if(!RelayEnrollmentPolicy.selectedDocument(uri.getScheme(),uri.getAuthority(),
                    android.provider.DocumentsContract.isDocumentUri(this,uri),
                    android.provider.DocumentsContract.isTreeUri(uri),
                    (data.getFlags()&Intent.FLAG_GRANT_READ_URI_PERMISSION)!=0,
                    checkUriPermission(uri,android.os.Process.myPid(),android.os.Process.myUid(),
                    Intent.FLAG_GRANT_READ_URI_PERMISSION)==android.content.pm.PackageManager.PERMISSION_GRANTED,
                    (data.getFlags()&Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)!=0,
                    clipCount,clipMatches)){
                finishRelayEnrollment(ticket,null,2);return;
            }
        }catch(RuntimeException unavailable){finishRelayEnrollment(ticket,null,2);return;}
        relayCancellation=new CancellationSignal();
        try{launchRelayEnrollmentReader(new WeakReference<>(this),getApplicationContext().getContentResolver(),ticket,uri,relayCancellation);}
        catch(RuntimeException|OutOfMemoryError unavailable){finishRelayEnrollment(ticket,null,2);}
    }
    private static void launchRelayEnrollmentReader(WeakReference<RescueActivity> activity,
            android.content.ContentResolver resolver,RelayEnrollmentPolicy.Ticket ticket,Uri uri,CancellationSignal signal){
        new Thread(new Runnable(){public void run(){
            byte[] bytes=null;
            try(android.content.res.AssetFileDescriptor descriptor=resolver.openAssetFileDescriptor(uri,"r",signal)){
                if(descriptor==null)throw new java.io.IOException("Metadata unavailable");
                long length=descriptor.getLength();
                if(length>RelayEnrollmentPolicy.MAX_METADATA_BYTES)throw new java.io.IOException("Metadata size");
                try(InputStream source=descriptor.createInputStream()){
                    bytes=RelayEnrollmentPolicy.readMetadata(source);
                }
                signal.throwIfCanceled();
            }catch(java.io.IOException|RuntimeException|OutOfMemoryError unavailable){
                RelayEnrollmentPolicy.wipe(bytes);bytes=null;
            }finally{PublicTreeGate.releaseNetwork(ticket);}
            final byte[] checked=bytes;
            boolean posted=false;
            try{
                posted=new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                    RescueActivity live=activity.get();
                    if(live!=null)live.finishRelayEnrollment(ticket,checked,checked==null?2:1);
                    else RelayEnrollmentPolicy.wipe(checked);
                }});
            }finally{if(!posted)RelayEnrollmentPolicy.wipe(checked);}
        }},"agent-rescue-enrollment-read").start();
    }
    private void finishRelayEnrollment(RelayEnrollmentPolicy.Ticket ticket,byte[] bytes,int status){
        PublicTreeGate.releaseNetwork(ticket);
        if(!relayEnrollment.complete(ticket,session)){RelayEnrollmentPolicy.wipe(bytes);return;}
        relayCancellation=null;
        if(!RelayPairingBuildConfig.ENABLED
                ||!RelayEnrollmentPolicy.exactResult(ticket,session,lastRelayRequest,!isDestroyed(),relayPickerScreen())){RelayEnrollmentPolicy.wipe(bytes);return;}
        clearPendingRelayResult();
        pendingRelayTicket=ticket;pendingRelayBytes=bytes;pendingRelayStatus=status;
        deliverPendingRelayResult();
    }
    private void deliverPendingRelayResult(){
        if(!RelayPairingBuildConfig.ENABLED||!authForeground||pendingRelayTicket==null)return;
        RelayEnrollmentPolicy.Ticket ticket=pendingRelayTicket;
        byte[] bytes=pendingRelayBytes;int status=pendingRelayStatus;
        pendingRelayTicket=null;pendingRelayBytes=null;pendingRelayStatus=0;
        try{
            if(RelayEnrollmentPolicy.exactResult(ticket,session,lastRelayRequest,!isDestroyed(),relayPickerScreen()))
                nativeImportedRelayEnrollment(ticket.owner,ticket.request,bytes==null?new byte[0]:bytes,status);
        }finally{RelayEnrollmentPolicy.wipe(bytes);}
    }
    private void clearPendingRelayResult(){
        RelayEnrollmentPolicy.wipe(pendingRelayBytes);
        pendingRelayTicket=null;pendingRelayBytes=null;pendingRelayStatus=0;
    }
    private void discardRelayEnrollment(){
        ++relayLifecycleEpoch;
        clearRelayField();clearPendingRelayResult();
        if(!relayEnrollment.discard())return;
        CancellationSignal signal=relayCancellation;
        if(signal!=null&&relayCancelBusy.compareAndSet(false,true)){
            try{new Thread(new Runnable(){public void run(){
                try{signal.cancel();}catch(RuntimeException ignored){}
                finally{relayCancelBusy.set(false);}
            }},"agent-rescue-enrollment-cancel").start();}
            catch(RuntimeException unavailable){relayCancelBusy.set(false);}
        }
    }
    private void addPairingFingerprintField(long request){
        if(!RelayPairingBuildConfig.ENABLED)return;
        mountRelayField(request,64,"Independently verified backend fingerprint","Verify fingerprint");
    }
    private void addPairingCodeField(long request){
        if(!RelayPairingBuildConfig.ENABLED)return;
        mountRelayField(request,32,"One-time pairing code","Review pairing");
    }
    private void mountRelayField(long request,int size,String label,String button){
        if(!RelayPairingBuildConfig.ENABLED||!authForeground||session<=0||isDestroyed()||request<=lastRelayRequest
                ||content==null||root==null||relayFieldTicket!=null
                ||(size==64&&!"Verify backend fingerprint".equals(pendingTitle))
                ||(size==32&&!"Enter one-time pairing code".equals(pendingTitle)))return;
        lastRelayRequest=request;
        RelayEnrollmentPolicy.FieldTicket ticket=relayEnrollment.mountField(session,request,size);
        if(ticket==null)return;
        relayFieldTicket=ticket;
        try{
            protectRoot();
            relayFieldPanel=vertical();
            SecurePairingField.Entry field=new SecurePairingField.Entry(this);
            credentialField(relayFieldPanel,label,field);
            relayField=new SecurePairingField(getWindow(),field,size);
            final SecureScreenRoot mounted=root;
            relayFieldPanel.addView(credentialButton(button,true,new View.OnClickListener(){public void onClick(View v){
                if(root==mounted&&v.isAttachedToWindow())submitRelayField(ticket);
            }}));
            relayFieldPanel.addView(credentialButton("Cancel and discard",false,new View.OnClickListener(){public void onClick(View v){
                if(root==mounted&&v.isAttachedToWindow()&&authForeground&&relayFieldTicket==ticket){
                    clearRelayField();onBackPressed();
                }
            }}));
            content.addView(relayFieldPanel,new LinearLayout.LayoutParams(-1,-2));
        }catch(RuntimeException unavailable){clearRelayField();}
    }
    private void submitRelayField(RelayEnrollmentPolicy.FieldTicket ticket){
        if(!RelayPairingBuildConfig.ENABLED||!authForeground||isDestroyed()||ticket!=relayFieldTicket
                ||ticket.request!=lastRelayRequest||!relayEnrollment.consumeField(ticket,session))return;
        SecurePairingField field=relayField;relayField=null;relayFieldTicket=null;
        byte[] bytes=field==null?null:field.consume();
        try{
            hideCredentialKeyboard();
            if(relayFieldPanel!=null)relayFieldPanel.removeAllViews();
            relayFieldPanel=null;
            if(ticket.size==64)nativeSubmitRelayFingerprint(ticket.owner,ticket.request,bytes==null?new byte[0]:bytes);
            else nativeSubmitRelayCode(ticket.owner,ticket.request,bytes==null?new byte[0]:bytes);
        }finally{RelayEnrollmentPolicy.wipe(bytes);}
    }
    private void clearRelayField(){
        relayEnrollment.discardField();relayFieldTicket=null;
        SecurePairingField field=relayField;relayField=null;
        if(field!=null)field.discard();
        if(relayFieldPanel!=null){hideCredentialKeyboard();relayFieldPanel.removeAllViews();relayFieldPanel=null;}
    }

    // Rust performs bounded fixed-target HTTPS, pack and tree validation.
    // Java only schedules work and delivers a matching live-session result.
    private native byte[] nativeFetchPublicRemote(String repoOwner,String repo);
    private native void nativePublicRemoteResult(long owner,byte[] data);
    private native String nativeFetchPublicTree(long session,long requestId,String owner,String repo,String branch,String reviewedOid);
    private native void nativePublicTreeResult(long session,long requestId,String json,int status);
    private native boolean nativeFetchPublicNote(long session,long requestId,String owner,String repo,
            String branch,String reviewedOid,String path,String blobId);
    private native void nativePublicNoteResult(long session,long requestId,int status);
    // Dedicated auth ABI, intentionally unreachable until Rust registers the
    // exact reviewed request and calls addCredentialFields. No generic action
    // or String-valued credential route.
    private native boolean nativeFetchAuthenticatedGit(long session,long requestId,String owner,String repo,
            String branch,String reviewedOid,int purpose,byte[] username,byte[] token);
    private native boolean nativeFetchAuthenticatedGitNote(long session,long requestId,String owner,String repo,
            String branch,String reviewedOid,String path,String blobId,byte[] username,byte[] token);
    private native void nativeAuthenticatedGitResult(long session,long requestId,int status);
    private native void nativeDiscardAuthenticatedGitState(long session);
    // Local isolated checkout uses only the sealed Rust request token.
    // No Java path, body, credential or success status crosses this ABI.
    private native void nativeRunPrivateCheckout(long session,long requestId);
    private native void nativePrivateCheckoutResult(long session,long requestId);
    private final CheckoutWorkerPolicy checkoutWorker=new CheckoutWorkerPolicy();
    private CheckoutWorkerPolicy.Ticket checkoutTicket;
    private long checkoutGeneration,lastCheckoutRequest;
    private final CredentialWorkerPolicy credentialWorker=new CredentialWorkerPolicy();
    private CredentialWorkerPolicy.Review credentialReview;
    private SecureCredentialFields credentialFields;
    private LinearLayout credentialPanel;
    private long lastCredentialRequest;
    private boolean authForeground;
    private long authLifecycleEpoch;
    private static final int MAX_TREE_JSON_BYTES=512*1024;
    private final PublicTreeGate publicTree=new PublicTreeGate();
    private final PublicTreeGate publicNote=new PublicTreeGate();

    /** Main-thread identity gate, including deferred launch failures. */
    static final class PublicTreeGate {
        // Every reference, tree or note worker keeps the process-wide
        // reservation until its native call returns, even after Activity
        // destruction. Only that exact worker can release its reservation.
        private static final AtomicReference<Object> networkOwner=new AtomicReference<>();
        static boolean networkBusy(){return networkOwner.get()!=null;}
        static boolean reserveNetwork(Object attempt){
            return attempt!=null&&networkOwner.compareAndSet(null,attempt);
        }
        static boolean releaseNetwork(Object attempt){
            return attempt!=null&&networkOwner.compareAndSet(attempt,null);
        }

        // The worker may skip a request discarded before it actually starts.
        private volatile Object latest;
        private Object active;
        Object newAttempt(){latest=new Object();return latest;}
        boolean isLatest(Object attempt){return attempt!=null&&attempt==latest;}
        boolean busy(){return active!=null;}
        boolean claim(Object attempt){
            if(active!=null||!isLatest(attempt))return false;
            active=attempt;
            return true;
        }
        boolean complete(Object attempt){
            if(attempt==null||attempt!=active)return false;
            active=null;
            return isLatest(attempt);
        }
        void discard(){latest=null;}
        static String checkedJson(String response){
            if(response==null||response.isEmpty()||response.length()>MAX_TREE_JSON_BYTES
                    ||response.getBytes(StandardCharsets.UTF_8).length>MAX_TREE_JSON_BYTES)return "";
            return response;
        }
    }

    private boolean networkWorkPending(){
        return remoteChecking||publicTree.busy()||publicNote.busy()||credentialWorker.busy()
                ||CredentialWorkerPolicy.workerBusy()||PublicTreeGate.networkBusy()
                ||checkoutWorker.busy()||CheckoutWorkerPolicy.workerBusy()||relayEnrollment.busy();
    }
    private boolean storageWorkPending(){
        return importPicking||importReading||exportPicking||exportWriting
                ||vaultImport.busy()||vaultWorkerBusy.get()||MarkdownExportPolicy.writeBusy()
                ||checkoutWorker.busy()||CheckoutWorkerPolicy.workerBusy();
    }
    /**
     * Native invokes this once after the separately confirmed pending screen
     * has been rendered. The worker only receives an exact opaque request.
     */
    private void beginPrivateCheckout(long requestId){
        final long owner=session;
        if(owner<=0||isDestroyed()||!authForeground||!LayoutPolicy.checkoutPendingScreen(displayedTitle)
                ||requestId<=lastCheckoutRequest||requestId<=0)return;
        lastCheckoutRequest=requestId;
        final long generation=++checkoutGeneration;
        if(storageWorkPending()||networkWorkPending()){
            postCheckoutUnavailable(owner,requestId,generation);return;
        }
        CheckoutWorkerPolicy.Ticket ticket=checkoutWorker.begin(owner,requestId,generation,true);
        if(ticket==null){
            postCheckoutUnavailable(owner,requestId,generation);return;
        }
        if(!PublicTreeGate.reserveNetwork(ticket)){
            checkoutWorker.cancel(ticket);
            postCheckoutUnavailable(owner,requestId,generation);return;
        }
        checkoutTicket=ticket;
        if(!checkoutWorker.dispatch(ticket,owner,requestId,generation,true)){
            discardPrivateCheckout();
            postCheckoutUnavailable(owner,requestId,checkoutGeneration);return;
        }
        try{
            launchCheckoutWorker(new WeakReference<>(this),ticket);
        }catch(RuntimeException|OutOfMemoryError unavailable){
            // Scheduling failure after dispatch carries no Java success status.
            CheckoutWorkerPolicy.finish(ticket);
            PublicTreeGate.releaseNetwork(ticket);
            postCheckoutFinished(ticket);
        }
    }

    private static void launchCheckoutWorker(WeakReference<RescueActivity> activity,
            CheckoutWorkerPolicy.Ticket ticket){
        new Thread(new Runnable(){@Override public void run(){
            try{
                RescueActivity live=activity.get();
                if(live!=null&&CheckoutWorkerPolicy.claimNativeRun(ticket))
                    live.nativeRunPrivateCheckout(ticket.session,ticket.request);
            }catch(RuntimeException|LinkageError unavailable){
                // No exception text, paths or result claims in Java logs.
            }finally{
                CheckoutWorkerPolicy.finish(ticket);
                PublicTreeGate.releaseNetwork(ticket);
            }
            new Handler(Looper.getMainLooper()).post(new Runnable(){@Override public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishPrivateCheckout(ticket);
            }});
        }},"agent-rescue-private-checkout").start();
    }

    private void postCheckoutFinished(CheckoutWorkerPolicy.Ticket ticket){
        new Handler(Looper.getMainLooper()).post(new Runnable(){@Override public void run(){
            finishPrivateCheckout(ticket);
        }});
    }

    private void finishPrivateCheckout(CheckoutWorkerPolicy.Ticket ticket){
        boolean deliver=checkoutWorker.complete(ticket,session,lastCheckoutRequest,checkoutGeneration,
                authForeground&&!isDestroyed()&&LayoutPolicy.checkoutPendingScreen(displayedTitle));
        if(ticket==checkoutTicket)checkoutTicket=null;
        if(deliver)nativePrivateCheckoutResult(ticket.session,ticket.request);
    }

    private void postCheckoutUnavailable(long owner,long request,long generation){
        new Handler(Looper.getMainLooper()).post(new Runnable(){@Override public void run(){
            // No worker was dispatched. Rust decides from absent typed result.
            if(authForeground&&!isDestroyed()&&session==owner&&request==lastCheckoutRequest
                    &&generation==checkoutGeneration&&LayoutPolicy.checkoutPendingScreen(displayedTitle))
                nativePrivateCheckoutResult(owner,request);
        }});
    }

    /** Retire delivery without asserting that native publication did not occur. */
    private void discardPrivateCheckout(){
        ++checkoutGeneration;
        CheckoutWorkerPolicy.Ticket ticket=checkoutTicket;checkoutTicket=null;
        if(checkoutWorker.cancel(ticket)==CheckoutWorkerPolicy.CancelResult.BEFORE_DISPATCH)
            PublicTreeGate.releaseNetwork(ticket);
    }

    private void reportRemote(long owner,byte[] data){
        if(owner!=0&&session==owner&&!isDestroyed())nativePublicRemoteResult(owner,data);
    }
    private void beginPublicRemoteCheck(final String repoOwner,final String repo){
        final long owner=session;
        if(owner==0||isDestroyed()||remoteChecking)return;
        final Object attempt=new Object();
        if(storageWorkPending()||networkWorkPending()||!PublicTreeGate.reserveNetwork(attempt)){
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                reportRemote(owner,new byte[0]);
            }});
            return;
        }
        remoteChecking=true;
        try {new Thread(new Runnable(){public void run(){
            byte[] bytes;
            try {bytes=nativeFetchPublicRemote(repoOwner,repo);}
            catch(RuntimeException failed){bytes=new byte[0];}
            finally {PublicTreeGate.releaseNetwork(attempt);}
            final byte[] result=bytes==null?new byte[0]:bytes;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                remoteChecking=false;
                reportRemote(owner,result);
            }});
        }},"agent-rescue-remote-ref").start();}
        catch(RuntimeException unavailable){
            PublicTreeGate.releaseNetwork(attempt);
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                remoteChecking=false;
                reportRemote(owner,new byte[0]);
            }});
        }
    }

    private void beginPublicTreeFetch(final String repoOwner,final String repo,
            final String branch,final String reviewedOid,final long requestId){
        final long owner=session;
        if(owner==0||isDestroyed())return;
        final Object attempt=publicTree.newAttempt();
        if(requestId<=0||storageWorkPending()||networkWorkPending()||!PublicTreeGate.reserveNetwork(attempt)){
            postPublicTreeFailure(owner,requestId,attempt);
            return;
        }
        if(!publicTree.claim(attempt)){
            PublicTreeGate.releaseNetwork(attempt);
            postPublicTreeFailure(owner,requestId,attempt);
            return;
        }
        try {
            launchPublicTreeWorker(new WeakReference<>(this),owner,requestId,attempt,repoOwner,repo,branch,reviewedOid);
        } catch(RuntimeException unavailable) {
            PublicTreeGate.releaseNetwork(attempt);
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                finishPublicTree(owner,requestId,attempt,"",2);
            }});
        }
    }

    private static void launchPublicTreeWorker(WeakReference<RescueActivity> activity,long owner,
            long requestId,Object attempt,String repoOwner,String repo,String branch,String reviewedOid){
        new Thread(new Runnable(){public void run(){
            String json="";
            try {
                RescueActivity live=activity.get();
                if(live!=null&&live.publicTree.isLatest(attempt)){
                    String response=live.nativeFetchPublicTree(owner,requestId,repoOwner,repo,branch,reviewedOid);
                    // Bound the bridge response again before posting it. Rust has
                    // already enforced byte and JSON limits before creating it.
                    json=PublicTreeGate.checkedJson(response);
                }
            } catch(RuntimeException ignored) {
                // No raw response, repository details or private data in logs.
            } finally {
                PublicTreeGate.releaseNetwork(attempt);
            }
            final String checked=json;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishPublicTree(owner,requestId,attempt,checked,checked.isEmpty()?2:1);
            }});
        }},"agent-rescue-public-tree").start();
    }

    private void postPublicTreeFailure(long owner,long requestId,Object attempt){
        new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
            if(publicTree.isLatest(attempt))reportPublicTree(owner,requestId,"",2);
        }});
    }

    private void finishPublicTree(long owner,long requestId,Object attempt,String json,int status){
        if(publicTree.complete(attempt))reportPublicTree(owner,requestId,json,status);
    }

    private void reportPublicTree(long owner,long requestId,String json,int status){
        if(owner!=0&&session==owner&&!isDestroyed())
            nativePublicTreeResult(owner,requestId,status==1?json:"",status==1?1:2);
    }

    // Rust has invalidated its pending selection; do not deliver any late
    // callback. Do not release the actual worker reservation early.
    private void discardPublicTreeFetch(){publicTree.discard();}

    // Public note bodies and decoded pack objects stay in Rust at the worker
    // boundary. Java receives only the explicitly reviewed public source labels
    // and returns a request-scoped status, not JSON, content bytes or objects.
    private void beginPublicNoteFetch(final String repoOwner,final String repo,final String branch,
            final String reviewedOid,final String path,final String blobId,final long requestId){
        final long owner=session;
        if(owner==0||isDestroyed())return;
        final Object attempt=publicNote.newAttempt();
        if(requestId<=0||storageWorkPending()||networkWorkPending()
                ||!PublicTreeGate.reserveNetwork(attempt)){
            postPublicNoteFailure(owner,requestId,attempt);
            return;
        }
        if(!publicNote.claim(attempt)){
            PublicTreeGate.releaseNetwork(attempt);
            postPublicNoteFailure(owner,requestId,attempt);
            return;
        }
        try {
            launchPublicNoteWorker(new WeakReference<>(this),owner,requestId,attempt,
                    repoOwner,repo,branch,reviewedOid,path,blobId);
        } catch(RuntimeException unavailable) {
            PublicTreeGate.releaseNetwork(attempt);
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                finishPublicNote(owner,requestId,attempt,2);
            }});
        }
    }

    private static void launchPublicNoteWorker(WeakReference<RescueActivity> activity,long owner,
            long requestId,Object attempt,String repoOwner,String repo,String branch,
            String reviewedOid,String path,String blobId){
        new Thread(new Runnable(){public void run(){
            boolean success=false;
            try {
                RescueActivity live=activity.get();
                if(live!=null&&live.publicNote.isLatest(attempt))
                    success=live.nativeFetchPublicNote(owner,requestId,repoOwner,repo,branch,
                            reviewedOid,path,blobId);
            } catch(RuntimeException ignored) {
                // No source labels, returned note text or raw objects in logs.
            } finally {
                PublicTreeGate.releaseNetwork(attempt);
            }
            final int status=success?1:2;
            new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishPublicNote(owner,requestId,attempt,status);
            }});
        }},"agent-rescue-public-note").start();
    }

    private void postPublicNoteFailure(long owner,long requestId,Object attempt){
        new Handler(Looper.getMainLooper()).post(new Runnable(){public void run(){
            if(publicNote.isLatest(attempt))reportPublicNote(owner,requestId,2);
        }});
    }

    private void finishPublicNote(long owner,long requestId,Object attempt,int status){
        if(publicNote.complete(attempt))reportPublicNote(owner,requestId,status);
    }

    private void reportPublicNote(long owner,long requestId,int status){
        if(owner!=0&&session==owner&&!isDestroyed())
            nativePublicNoteResult(owner,requestId,status==1?1:2);
    }

    // Rust owns and invalidates the corresponding candidate/request registry.
    // Java suppresses callbacks immediately but never releases a running worker.
    private void discardPublicNoteFetch(){publicNote.discard();}

    /**
     * Called only by a reviewed native credential-entry widget. Purpose 1 is
     * refs, purpose 2 is the exact reviewed shallow branch/OID. The native
     * controller must reserve the request before rendering, and never reuse it.
     */
    private void addCredentialFields(long requestId,String repoOwner,String repo,String branch,
            String reviewedOid,int purpose){
        // The default APK has neither this capability nor its native symbols.
        if(!AuthGitBuildConfig.ENABLED)return;
        mountCredentialFields(session,requestId,CredentialWorkerPolicy.Review.fromRenderer(
                session,requestId,repoOwner,repo,branch,reviewedOid,purpose));
    }

    private void addNoteCredentialFields(long requestId,String repoOwner,String repo,String branch,
            String reviewedOid,String path,String blobId){
        if(!AuthGitBuildConfig.ENABLED)return;
        mountCredentialFields(session,requestId,CredentialWorkerPolicy.Review.note(
                session,requestId,repoOwner,repo,branch,reviewedOid,path,blobId));
    }

    private void mountCredentialFields(long owner,long requestId,CredentialWorkerPolicy.Review review){
        if(!AuthGitBuildConfig.ENABLED||!authForeground||owner==0||session!=owner||isDestroyed()||requestId<=lastCredentialRequest)return;
        if(credentialReview!=null)cancelCredentialReview(credentialReview,0,false);
        // New reviewed requests can only supersede a cleared or idle previous
        // request. Even immediate failures are delivered asynchronously.
        lastCredentialRequest=requestId;
        if(review==null||content==null||storageWorkPending()||networkWorkPending()
                ||!PublicTreeGate.reserveNetwork(review)){
            postAuthenticatedStatus(owner,requestId,2);return;
        }
        if(!credentialWorker.begin(review)){
            PublicTreeGate.releaseNetwork(review);postAuthenticatedStatus(owner,requestId,2);return;
        }
        credentialReview=review;
        try{
            // Defend even if a future renderer changes the secure screen title.
            protectRoot();
            LinearLayout panel=vertical();
            credentialPanel=panel;
            panel.addView(label("One-time GitHub read · "+review.owner+"/"+review.repo,16,foreground,true));
            if(review.purpose==CredentialWorkerPolicy.Purpose.NOTE_READ){
                panel.addView(label("Purpose: read only the exact reviewed Markdown note.",14,secondary,false));
                panel.addView(label("Reviewed branch: "+review.branch+" · "+review.reviewedOid,14,secondary,false));
                panel.addView(label("Reviewed path: "+review.path,14,secondary,false));
                panel.addView(label("Reviewed blob: "+review.blobId,14,secondary,false));
            }else if(review.purpose==CredentialWorkerPolicy.Purpose.SHALLOW_TREE){
                panel.addView(label("Purpose: read-only shallow tree inspection.",14,secondary,false));
                panel.addView(label("Reviewed branch: "+review.branch+" · "+review.reviewedOid,14,secondary,false));
            }else panel.addView(label("Purpose: read repository references only.",14,secondary,false));
            space(panel,8);
            panel.addView(label("Credentials are not saved. No commit, push or sync. Leaving discards this entry/result.",14,secondary,false));
            EditText username=credentialField(panel,"GitHub username");
            EditText token=credentialField(panel,"Read-scoped token");
            credentialFields=SecureCredentialFields.configure(getWindow(),review,username,token);
            final CredentialWorkerPolicy.Review exactReview=review;
            panel.addView(credentialButton("Submit one-time read",true,new View.OnClickListener(){
                @Override public void onClick(View ignored){submitCredentialFields(exactReview);}
            }));
            panel.addView(credentialButton("Cancel and discard credentials",false,new View.OnClickListener(){
                @Override public void onClick(View ignored){cancelCredentialReview(exactReview,0,true);}
            }));
            content.addView(panel,new LinearLayout.LayoutParams(-1,-2));
            space(content,8);
        }catch(RuntimeException unavailable){
            cancelCredentialReview(review,2,true);
        }
    }

    private EditText credentialField(LinearLayout panel,String title){
        return credentialField(panel,title,new EditText(this));
    }
    private EditText credentialField(LinearLayout panel,String title,EditText field){
        space(panel,12);
        TextView fieldLabel=label(title,14,secondary,true);
        field.setId(View.generateViewId());
        field.setTextColor(foreground);field.setHintTextColor(secondary);field.setTextSize(17);
        field.setBackground(interactive(this.panel,border,6));
        field.setMinHeight(dp(56));field.setPadding(dp(14),dp(12),dp(14),dp(12));
        fieldLabel.setLabelFor(field.getId());panel.addView(fieldLabel);space(panel,8);
        panel.addView(field,new LinearLayout.LayoutParams(-1,-2));
        // Never assign this to the generic input field or save its text.
        return field;
    }

    private Button credentialButton(String title,boolean primary,View.OnClickListener listener){
        Button button=new Button(this);button.setAllCaps(false);button.setText(title);
        button.setTextSize(15);button.setTextColor(primary?onAccent:foreground);
        button.setSingleLine(false);button.setMaxLines(Integer.MAX_VALUE);
        button.setMinHeight(dp(54));button.setMinimumHeight(dp(54));
        button.setMinWidth(0);button.setMinimumWidth(0);
        button.setPadding(dp(16),dp(11),dp(16),dp(11));
        button.setBackground(interactive(primary?accent:bg,primary?0:border,9));
        button.setBackgroundTintList(null);button.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);params.topMargin=dp(10);
        button.setLayoutParams(params);button.setOnClickListener(listener);return button;
    }

    private void submitCredentialFields(CredentialWorkerPolicy.Review review){
        if(!authForeground||review!=credentialReview||credentialFields==null||session!=review.session||isDestroyed())return;
        SecureCredentialFields fields=credentialFields;
        credentialFields=null;
        CredentialWorkerPolicy.Task task=fields.submit(credentialWorker);
        if(task==null){cancelCredentialReview(review,2,true);return;}
        // Remove both entry fields and submit control before scheduling. Never
        // retain or restore entered credentials during controller re-render.
        try{
            hideCredentialKeyboard();
            LinearLayout entry=credentialPanel;
            if(entry!=null){
                entry.removeAllViews();
                entry.addView(label("Reading the reviewed target. Cancel to discard the result.",15,foreground,false));
                entry.addView(credentialButton("Cancel and discard result",false,new View.OnClickListener(){
                    @Override public void onClick(View ignored){cancelCredentialReview(review,0,true);}
                }));
            }
            launchAuthenticatedWorker(new WeakReference<>(this),review,task);
        }catch(RuntimeException unavailable){cancelCredentialReview(review,2,true);}
    }

    private static void launchAuthenticatedWorker(WeakReference<RescueActivity> activity,
            CredentialWorkerPolicy.Review review,CredentialWorkerPolicy.Task task){
        new Thread(new Runnable(){@Override public void run(){
            try{
                task.run(new CredentialWorkerPolicy.Operation(){
                    @Override public boolean run(CredentialWorkerPolicy.Review exact,byte[] username,byte[] token){
                        RescueActivity live=activity.get();
                        if(!AuthGitBuildConfig.ENABLED||live==null)return false;
                        if(exact.purpose==CredentialWorkerPolicy.Purpose.NOTE_READ)
                            return live.nativeFetchAuthenticatedGitNote(exact.session,exact.request,exact.owner,
                                    exact.repo,exact.branch,exact.reviewedOid,exact.path,exact.blobId,username,token);
                        int purpose=exact.wirePurpose();
                        return live.nativeFetchAuthenticatedGit(exact.session,exact.request,exact.owner,exact.repo,
                                exact.branch,exact.reviewedOid,purpose,username,token);
                    }
                });
            }catch(LinkageError unavailable){
                // Unwired preview must fail closed, never simulate a result.
            }finally{
                PublicTreeGate.releaseNetwork(review);
            }
            new Handler(Looper.getMainLooper()).post(new Runnable(){@Override public void run(){
                RescueActivity live=activity.get();
                if(live!=null)live.finishAuthenticatedWorker(review,task);
            }});
        }},"agent-rescue-auth-read").start();
    }

    private void finishAuthenticatedWorker(CredentialWorkerPolicy.Review review,CredentialWorkerPolicy.Task task){
        int status=credentialWorker.complete(task,review.session,review.request);
        if(review!=credentialReview)return;
        credentialReview=null;credentialFields=null;credentialPanel=null;
        if(status!=0)reportAuthenticatedStatus(review.session,review.request,status);
    }

    /** Silent native discard after Rust has invalidated the exact request. */
    private void discardAuthenticatedGit(){
        CredentialWorkerPolicy.Review review=credentialReview;
        if(review!=null)cancelCredentialReview(review,0,false);
    }

    private void cancelCredentialReview(CredentialWorkerPolicy.Review review,int status,boolean notify){
        if(review==null||review!=credentialReview)return;
        credentialReview=null;
        SecureCredentialFields fields=credentialFields;credentialFields=null;
        LinearLayout panel=credentialPanel;credentialPanel=null;
        try{
            if(fields!=null)fields.discard(credentialWorker);
            else credentialWorker.discard(review);
            if(panel!=null){hideCredentialKeyboard();panel.removeAllViews();}
        }catch(RuntimeException unavailable){
            credentialWorker.discard(review);
        }finally{
            // A running native call retains the shared reservation until its
            // worker actually returns. Queued/discarded input releases immediately.
            if(!credentialWorker.busy())PublicTreeGate.releaseNetwork(review);
            if(notify)postAuthenticatedStatus(review.session,review.request,status);
        }
    }

    private void hideCredentialKeyboard(){
        try{
            View focused=getCurrentFocus();
            if(focused!=null){
                android.view.inputmethod.InputMethodManager ime=(android.view.inputmethod.InputMethodManager)
                        getSystemService(INPUT_METHOD_SERVICE);
                if(ime!=null)ime.hideSoftInputFromWindow(focused.getWindowToken(),0);
            }
        }catch(RuntimeException unavailable){
            // Never let a keyboard service failure skip clearing the entry.
        }
    }

    private void cancelAuthenticatedForLifecycle(){
        CredentialWorkerPolicy.Review review=credentialReview;
        if(review!=null)cancelCredentialReview(review,0,true);
    }

    // Only OS lifecycle callbacks call this synchronously, never a renderer
    // invoked while the native controller is borrowed. Rust also clears any
    // completed credentialed result even when no Java worker is active.
    private void clearTransientLifecycleState(){
        discardPrivateCheckout();
        // OS lifecycle invalidates even an immediate failure queued before the
        // pause. Rust is synchronously informed, so no delayed cancel callback.
        ++authLifecycleEpoch;
        CredentialWorkerPolicy.Review review=credentialReview;
        if(review!=null)cancelCredentialReview(review,0,false);
        // Paused activities may still be visible in split-screen. Remove the
        // transient body/consent or historical checkout review hierarchy now;
        // retain FLAG_SECURE until the actual native replacement is drawn.
        // Noncredentialed checkout state is revalidated/discarded by Rust's
        // existing resume/configuration entry points, not a new JNI call.
        if(root!=null&&LayoutPolicy.detachTransientReview(displayedTitle)&&!relayEnrollmentPending(session,lastRelayRequest))
            root.removeAllViews();
        if(AuthGitBuildConfig.ENABLED&&session!=0&&!isDestroyed())
            nativeDiscardAuthenticatedGitState(session);
    }

    private void postAuthenticatedStatus(long owner,long requestId,int status){
        final long postedEpoch=authLifecycleEpoch;
        new Handler(Looper.getMainLooper()).post(new Runnable(){@Override public void run(){
            if(LayoutPolicy.canDeliverAuthenticatedStatus(authForeground,!isDestroyed(),owner,session,
                    requestId,lastCredentialRequest,postedEpoch,authLifecycleEpoch))
                reportAuthenticatedStatus(owner,requestId,status);
        }});
    }
    private void reportAuthenticatedStatus(long owner,long requestId,int status){
        if(AuthGitBuildConfig.ENABLED&&LayoutPolicy.canDeliverAuthenticatedStatus(authForeground,!isDestroyed(),owner,session,requestId,lastCredentialRequest))
            nativeAuthenticatedGitResult(owner,requestId,status==1?1:status==0?0:2);
    }
    private long session;
    private LinearLayout content;
    private EditText input;
    private boolean dark;
    private int foreground;
    private int secondary;
    private int panel;
    private int accent;
    private boolean systemDark() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        // Task-switcher snapshots can also reveal workspace metadata.
        if(Build.VERSION.SDK_INT>=33)setRecentsScreenshotEnabled(false);
        if(Build.VERSION.SDK_INT>=30)getWindow().setDecorFitsSystemWindows(false);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        if(state!=null){
            vaultImport.restoreNextRequest(state.getInt("vault_next_request",vaultImport.nextRequest()));
            markdownExport.restoreNextRequest(state.getInt("markdown_export_next_request",markdownExport.nextRequest()));
            relayEnrollment.restoreNextRequest(state.getInt("relay_enrollment_next_request",relayEnrollment.nextRequest()));
        }
        session = nativeCreate(getFilesDir().getAbsolutePath(), systemDark());
        if(state!=null&&state.getBoolean("vault_source_pending"))Toast.makeText(this,"Previous vault source selection interrupted. No result retained.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("git_read_pending"))Toast.makeText(this,"Previous Git snapshot inspection interrupted. No result retained.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("remote_check_pending"))Toast.makeText(this,"Previous remote check interrupted. No result retained.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("public_tree_pending"))Toast.makeText(this,"Previous Git tree inspection interrupted. No result retained.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("public_note_pending"))Toast.makeText(this,"Previous Git note retrieval interrupted. No result retained.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("markdown_import_pending"))Toast.makeText(this,"Previous import interrupted; check copied notes before retrying.",Toast.LENGTH_LONG).show();
        if(state!=null&&state.getBoolean("markdown_export_pending"))Toast.makeText(this,"Previous export status unavailable; check the chosen file before retrying.",Toast.LENGTH_LONG).show();
    }
    @Override public void onConfigurationChanged(Configuration configuration) {
        discardRelayEnrollment();
        clearPrivateMetadataInput();
        clearTransientLifecycleState();
        super.onConfigurationChanged(configuration);
        if(session!=0){
            lifecycleRefresh=true;
            try{nativeConfiguration(session,systemDark());}finally{lifecycleRefresh=false;}
        }
    }
    @Override public void onResume() {
        super.onResume();
        authForeground=true;
        if(RelayPairingBuildConfig.ENABLED&&relayPickerScreen()&&relayEnrollment.busy()
                &&!relayEnrollment.resumeAfterPicker(session,lastRelayRequest))discardRelayEnrollment();
        if(session!=0){
            lifecycleRefresh=true;
            try{nativeResume(session);}finally{lifecycleRefresh=false;}
        }
        deliverPendingRelayResult();
    }
    @Override public void onBackPressed() {
        discardRelayEnrollment();
        discardPrivateCheckout();
        clearPrivateMetadataInput();
        cancelAuthenticatedForLifecycle();
        animateNext=true;
        if (session == 0 || !nativeBack(session)) super.onBackPressed();
        animateNext=false;
    }
    private void resetMotion(View view){if(view!=null){view.animate().cancel();view.setAlpha(1);view.setTranslationY(0);}}
    @Override public void onPause(){authForeground=false;clearRelayField();if(!relayEnrollment.expectedPickerPause(session,lastRelayRequest))discardRelayEnrollment();clearPrivateMetadataInput();clearTransientLifecycleState();resetMotion(content);resetMotion(feedbackTarget);super.onPause();}
    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putBoolean("markdown_export_pending",markdownExport.busy());
        state.putInt("markdown_export_next_request",markdownExport.nextRequest());
        state.putBoolean("markdown_import_pending",!vaultImport.busy()&&((importPicking&&!importGit)||(importReading&&!gitReading)));
        state.putBoolean("git_read_pending",(importPicking&&importGit)||gitReading);
        state.putBoolean("remote_check_pending",remoteChecking);
        state.putBoolean("public_tree_pending",publicTree.busy());
        state.putBoolean("public_note_pending",publicNote.busy());
        state.putBoolean("vault_source_pending",vaultImport.busy());
        state.putInt("vault_next_request",vaultImport.nextRequest());
        state.putInt("relay_enrollment_next_request",relayEnrollment.nextRequest());
    }
    @Override public void onDestroy() {
        authForeground=false;
        ++authLifecycleEpoch;
        discardRelayEnrollment();
        RelayEnrollmentPolicy.Ticket abandonedRelay=relayEnrollment.destroy();
        if(abandonedRelay!=null)PublicTreeGate.releaseNetwork(abandonedRelay);
        clearPrivateMetadataInput();
        discardAuthenticatedGit();
        discardPrivateCheckout();
        checkoutWorker.destroy();
        markdownExport.destroy();
        discardPublicNoteFetch();
        discardPublicTreeFetch();
        cancelVaultSourceImport();
        vaultImport.destroy();
        vaultCancellation=null;
        retainedInputDraft=null;
        exportPicking=false;
        importPicking=false;
        resetMotion(content);resetMotion(feedbackTarget);
        if (session != 0) {
            nativeDestroy(session);
            session = 0;
        }
        super.onDestroy();
    }
    private int dp(float val) {
        return Math.round(val * getResources().getDisplayMetrics().density);
    }
    private int bg, border, onAccent, mutedPanel;
    private SecureScreenRoot root;
    private LinearLayout nav, metricRow, toolbar, shell;
    private ScrollView scroll;
    private final ArrayList<Button> navItems=new ArrayList<>();
    private String pendingTitle="", displayedTitle="", pendingKey="", displayedKey="";
    private boolean committedFeedback=false;
    private View feedbackTarget, reviewPageAnchor;
    private boolean animateNext=false, railMode=false, restoreInputFocus=false;
    private boolean lifecycleRefresh=false,pageNavigationRequested=false,jumpPage=false;
    private String retainedInputDraft;
    private int restoreSelection,restoreSelectionEnd;
    private int metricCount, restoreY, widthDp, heightDp, bodyWidthDp;
    private float fontScale;
    private static final PathInterpolator SETTLE=new PathInterpolator(.2f,0f,0f,1f);
    private GradientDrawable surface(int fill, int stroke, float radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill); g.setCornerRadius(dp(radius));
        if (stroke != 0) g.setStroke(dp(1),stroke);
        return g;
    }
    private RippleDrawable interactive(int fill,int stroke,float radius) {
        android.graphics.drawable.StateListDrawable states=new android.graphics.drawable.StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,accent,radius));
        states.addState(new int[]{},surface(fill,stroke,radius));
        return new RippleDrawable(ColorStateList.valueOf(dark ? 0x33c6ed9c : 0x22000000),
            states,surface(Color.WHITE,0,radius));
    }
    private TextView label(String value,float size,int color,boolean medium) {
        TextView t=new TextView(this);
        t.setText(value); t.setTextSize(size); t.setTextColor(color);
        t.setTypeface(Typeface.create(medium ? "sans-serif-medium" : "sans-serif",Typeface.NORMAL));
        t.setIncludeFontPadding(false);
        t.setLineSpacing(dp(3),1f);
        return t;
    }
    private LinearLayout vertical() {
        LinearLayout v=new LinearLayout(this);v.setOrientation(LinearLayout.VERTICAL);return v;
    }
    private void space(LinearLayout parent,int amount) {
        View spacer=new View(this); parent.addView(spacer,new LinearLayout.LayoutParams(-1,dp(amount)));
        spacer.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    private void divider(LinearLayout parent) {
        View line=new View(this); line.setBackgroundColor(border);parent.addView(line,new LinearLayout.LayoutParams(-1,dp(1)));
        line.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    // Rust decides what is presented; Android handles keyboard, widgets and drawing.
    private void beginScreen(boolean isDark, String title, String destinationKey, long revision, boolean confirmed) {
        clearRelayField();
        if(!"Choose backend enrollment metadata".equals(title))discardRelayEnrollment();
        if(LayoutPolicy.checkoutPendingScreen(displayedTitle)&&!LayoutPolicy.checkoutPendingScreen(title))
            discardPrivateCheckout();
        clearPrivateMetadataInput();
        cancelAuthenticatedForLifecycle();
        dark=isDark;
        // Never lower protection while the previous private view is still
        // mounted. A nonprivate destination clears the flag only after replacement.
        boolean secure=LayoutPolicy.secureWindow(title);
        if(secure)getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        boolean same=destinationKey.equals(displayedKey);
        jumpPage=LayoutPolicy.jumpReviewPage(pageNavigationRequested,same,displayedTitle,title);
        reviewPageAnchor=null;
        retainedInputDraft=input!=null&&LayoutPolicy.preserveInputDraft(lifecycleRefresh,same,title)
                ?input.getText().toString():null;
        pendingKey=destinationKey;committedFeedback=confirmed;resetMotion(feedbackTarget);feedbackTarget=null;
        restoreY=same&&scroll!=null?scroll.getScrollY():0;
        pendingTitle=title;
        restoreInputFocus=same&&input!=null&&input.hasFocus();
        restoreSelection=restoreInputFocus?Math.max(0,input.getSelectionStart()):0;
        restoreSelectionEnd=restoreInputFocus?Math.max(0,input.getSelectionEnd()):0;
        resetMotion(content);
        Configuration config=getResources().getConfiguration();
        widthDp=config.screenWidthDp;heightDp=config.screenHeightDp;fontScale=config.fontScale;
        railMode=LayoutPolicy.rail(widthDp,heightDp,fontScale);
        bodyWidthDp=Math.min(640,widthDp-(railMode?(fontScale>1.5f?128:108):0));
        // Continuity console: forest surfaces and stitch accent.
        bg=dark?0xff152725:0xfff0f5ed;
        panel=dark?0xff213934:0xffe1eae1;
        mutedPanel=dark?0xff304a40:0xffd6e7d3;
        border=dark?0xff3e5951:0xffb8cabf;
        foreground=dark?0xffedf6ed:0xff17372d;
        secondary=dark?0xffa4b9b1:0xff4d6a5e;
        accent=dark?0xffc6ed9c:0xff285b39;
        onAccent=dark?0xff152725:0xffffffff;
        getWindow().setStatusBarColor(Build.VERSION.SDK_INT>=30?Color.TRANSPARENT:bg);getWindow().setNavigationBarColor(Build.VERSION.SDK_INT>=30?Color.TRANSPARENT:bg);
        getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        root=new SecureScreenRoot(this);root.setBackgroundColor(bg);
        if(secure)protectRoot();
        // API 30+: explicit edge-to-edge, with a single inset owner, including IME.
        if(Build.VERSION.SDK_INT>=30)root.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener(){
            @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets){
                Insets safe=insets.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout()|WindowInsets.Type.ime());
                view.setPadding(safe.left,safe.top,safe.right,safe.bottom);
                return WindowInsets.CONSUMED;
            }
        });
        int gutter=LayoutPolicy.gutter(bodyWidthDp);
        toolbar=new LinearLayout(this);toolbar.setGravity(Gravity.CENTER_VERTICAL);toolbar.setPadding(dp(gutter),dp(8),dp(gutter),dp(8));
        android.widget.ImageView mark=new android.widget.ImageView(this);mark.setImageDrawable(new RescueIcon("brand",accent,28));mark.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        toolbar.addView(mark,new LinearLayout.LayoutParams(dp(32),dp(32)));
        LinearLayout identity=vertical();
        TextView brand=label("Agent Rescue",18,foreground,true);brand.setSingleLine(true);brand.setEllipsize(TextUtils.TruncateAt.END);
        identity.addView(brand);
        LinearLayout.LayoutParams brandParams=new LinearLayout.LayoutParams(0,-2,1);brandParams.setMarginStart(dp(10));
        toolbar.addView(identity,brandParams);
        root.addView(toolbar,new LinearLayout.LayoutParams(-1,-2));
        shell=new LinearLayout(this);shell.setOrientation(railMode?LinearLayout.HORIZONTAL:LinearLayout.VERTICAL);
        root.addView(shell,new LinearLayout.LayoutParams(-1,0,1));
        scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setClipToPadding(true);
        scroll.setVerticalScrollBarEnabled(LayoutPolicy.pagedReview(title));
        if(LayoutPolicy.pagedReview(title))scroll.setScrollbarFadingEnabled(false);
        // Center wide form bodies while using the actual width for narrow phone content.
        android.widget.FrameLayout bodyFrame=new android.widget.FrameLayout(this);
        content=vertical();content.setPadding(dp(gutter),dp(18),dp(gutter),dp(24));content.setFocusableInTouchMode(true);
        if(!title.equals("Overview")&&!title.equals("Task details")&&!title.equals("Recovery queue")){
            TextView page=label(title,fontScale>1.3f?26:32,foreground,true);
            if(Build.VERSION.SDK_INT>=28)page.setAccessibilityHeading(true);
            content.addView(page,new LinearLayout.LayoutParams(-1,-2));space(content,8);
        }
        android.widget.FrameLayout.LayoutParams bodyParams=new android.widget.FrameLayout.LayoutParams(-1,-2,Gravity.TOP|Gravity.CENTER_HORIZONTAL);
        bodyFrame.addView(content,bodyParams);
        bodyFrame.addOnLayoutChangeListener(new View.OnLayoutChangeListener(){
            @Override public void onLayoutChange(View v,int l,int t,int r,int b,int ol,int ot,int or,int ob){
                int max=Math.min(r-l,dp(640));if(max<=0)return;
                android.view.ViewGroup.LayoutParams params=content.getLayoutParams();
                if(content.getParent()==v&&params.width!=max){params.width=max;content.setLayoutParams(params);}
            }
        });
        scroll.addView(bodyFrame,new ScrollView.LayoutParams(-1,-2));
        nav=vertical();nav.setGravity(Gravity.CENTER);nav.setPadding(dp(6),dp(6),dp(6),dp(6));
        nav.setBackgroundColor(bg);nav.setVisibility(View.GONE);
        navItems.clear();
        input=null;metricRow=null;metricCount=0;
    }
    private void finishScreen(){
        final boolean same=pendingKey.equals(displayedKey);
        if(railMode&&!navItems.isEmpty()){
            nav.setGravity(Gravity.TOP);
            for(Button item:navItems)nav.addView(item,new LinearLayout.LayoutParams(-1,-2));
            ScrollView railScroll=new ScrollView(this);railScroll.setFillViewport(true);railScroll.setBackgroundColor(bg);railScroll.addView(nav,new ScrollView.LayoutParams(-1,-2));
            shell.addView(railScroll,new LinearLayout.LayoutParams(dp(fontScale>1.5f?128:108),-1));
            shell.addView(scroll,new LinearLayout.LayoutParams(0,-1,1));
        }else{
            shell.setOrientation(LinearLayout.VERTICAL);
            shell.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
            if(!navItems.isEmpty()){
                int columns=LayoutPolicy.navColumns(widthDp,fontScale,navItems.size());
                LinearLayout row=null;
                for(int i=0;i<navItems.size();i++){
                    if(i%columns==0){row=new LinearLayout(this);row.setGravity(Gravity.CENTER);nav.addView(row,new LinearLayout.LayoutParams(-1,-2));}
                    LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);lp.setMargins(dp(2),0,dp(2),0);
                    row.addView(navItems.get(i),lp);
                }
                divider(shell);shell.addView(nav,new LinearLayout.LayoutParams(-1,-2));
            }
        }
        nav.setVisibility(navItems.isEmpty()?View.GONE:View.VISIBLE);
        if(input==null && getCurrentFocus() instanceof EditText){
            android.view.inputmethod.InputMethodManager ime=(android.view.inputmethod.InputMethodManager)getSystemService(INPUT_METHOD_SERVICE);
            if(ime!=null)ime.hideSoftInputFromWindow(getCurrentFocus().getWindowToken(),0);
        }
        setContentView(root);root.requestApplyInsets();
        if(!root.isProtected()&&!LayoutPolicy.secureWindow(pendingTitle)&&credentialReview==null)clearSecureAfterDraw(root);
        retainedInputDraft=null;
        if(restoreInputFocus&&input!=null){
            input.requestFocus();
            input.setSelection(Math.min(restoreSelection,input.length()),Math.min(restoreSelectionEnd,input.length()));
        }
        final ScrollView mounted=scroll;
        final int position=restoreY;
        AccessibilityManager am=(AccessibilityManager)getSystemService(ACCESSIBILITY_SERVICE);
        final boolean exploring=am!=null&&am.isTouchExplorationEnabled();
        final View anchor=reviewPageAnchor;
        if(jumpPage&&anchor!=null){
            // Explicit page controls land at the new page number instead of
            // forcing another long scroll through repeated source metadata.
            final Runnable showPage=new Runnable(){@Override public void run(){
                if(scroll!=mounted||!anchor.isAttachedToWindow()||!anchor.isLaidOut())return;
                Rect bounds=new Rect();anchor.getDrawingRect(bounds);
                mounted.offsetDescendantRectToMyCoords(anchor,bounds);
                mounted.scrollTo(0,Math.max(0,bounds.top-dp(8)));
                if(exploring)anchor.performAccessibilityAction(
                        android.view.accessibility.AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,null);
            }};
            if(mounted.isLaidOut()&&anchor.isLaidOut())mounted.post(showPage);
            else mounted.addOnLayoutChangeListener(new View.OnLayoutChangeListener(){
                @Override public void onLayoutChange(View view,int l,int t,int r,int b,int ol,int ot,int or,int ob){
                    if(!anchor.isLaidOut())return;
                    view.removeOnLayoutChangeListener(this);mounted.post(showPage);
                }
            });
        }else if(position>0)mounted.post(new Runnable(){@Override public void run(){if(scroll==mounted)mounted.scrollTo(0,position);}});
        MotionPolicy.Plan plan=MotionPolicy.planForScreen(animateNext,ValueAnimator.areAnimatorsEnabled(),exploring,
                displayedKey,pendingKey,same&&committedFeedback,pendingTitle,jumpPage);
        animateNext=false;displayedTitle=pendingTitle;displayedKey=pendingKey;committedFeedback=false;
        View target=plan.target==MotionPolicy.Target.CONTENT?content:plan.target==MotionPolicy.Target.CONFIRMED_FEEDBACK?feedbackTarget:null;
        if(target!=null&&plan.durationMs>0){
            target.setTranslationY(dp(plan.translationDp));target.setAlpha(plan.initialAlpha);
            target.animate().translationY(0).alpha(1).setDuration(plan.durationMs).setInterpolator(SETTLE).start();
        }
    }
    private void protectRoot(){
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        root.protect();
    }
    private void clearSecureAfterDraw(final SecureScreenRoot mountedRoot){
        if((getWindow().getAttributes().flags&WindowManager.LayoutParams.FLAG_SECURE)==0)return;
        // Wait for the replacement view's draw and the following frame rather
        // than exposing a previously submitted private frame during navigation.
        mountedRoot.getViewTreeObserver().addOnDrawListener(new android.view.ViewTreeObserver.OnDrawListener(){
            private boolean scheduled;
            @Override public void onDraw(){
                if(scheduled)return;
                scheduled=true;
                final android.view.ViewTreeObserver.OnDrawListener listener=this;
                mountedRoot.postOnAnimation(new Runnable(){@Override public void run(){
                    android.view.ViewTreeObserver observer=mountedRoot.getViewTreeObserver();
                    if(observer.isAlive())observer.removeOnDrawListener(listener);
                    if(credentialReview==null&&LayoutPolicy.canClearSecureWindow(root==mountedRoot,mountedRoot.isAttachedToWindow(),true,pendingTitle,mountedRoot.isProtected()))
                        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }});
            }
        });
    }
    private void addText(String value,int role) {
        metricRow=null;metricCount=0;
        if(role==5){
            TextView error=label(value,14,dark?0xffffc2b9:0xff882e29,true);
            error.setBackground(surface(dark?0xff3a2726:0xfff8e7e3,0,6));
            error.setPadding(dp(12),dp(12),dp(12),dp(12));
            error.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            content.addView(error,new LinearLayout.LayoutParams(-1,-2));space(content,8);
            return;
        }
        if(LayoutPolicy.requiresPrivateBody(role)){
            // Fail closed even if the native renderer introduces a new title.
            protectRoot();
            TextView exact=label(value,15,foreground,false);
            exact.setTypeface(Typeface.MONOSPACE);
            exact.setTextDirection(View.TEXT_DIRECTION_LTR);
            exact.setHorizontallyScrolling(false);
            exact.setMaxLines(Integer.MAX_VALUE);
            exact.setAutoLinkMask(0);exact.setLinksClickable(false);exact.setTextIsSelectable(false);
            exact.setIncludeFontPadding(true);
            exact.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);
            exact.setHyphenationFrequency(android.text.Layout.HYPHENATION_FREQUENCY_NONE);
            exact.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
            exact.setPadding(dp(10),dp(10),dp(10),dp(10));
            exact.setBackground(surface(panel,0,6));
            content.addView(exact,new LinearLayout.LayoutParams(-1,-2));
            space(content,8);
            return;
        }
        if(role==2){space(content,16);}
        TextView text=label(value,role==2?15:role==3?36:role==4?22:role==1?14:16,role==1?secondary:foreground,role>=2);
        if(role==3){text.setLetterSpacing(-.035f);text.setTextSize(fontScale>1.3f?28:34);}
        if(role>=2&&android.os.Build.VERSION.SDK_INT>=28)text.setAccessibilityHeading(true);
        text.setPadding(0,dp(role==3?12:4),0,dp(role==2?9:4));
        content.addView(text,new LinearLayout.LayoutParams(-1,-2));
        if(reviewPageAnchor==null&&LayoutPolicy.reviewPageAnchor(pendingTitle,value,role)){
            reviewPageAnchor=text;
            if(Build.VERSION.SDK_INT>=28)text.setAccessibilityHeading(true);
        }
    }
    private View.OnClickListener click(final int action){return click(action,false);}
    private View.OnClickListener click(final int action,final boolean reviewPageControl) {
        final SecureScreenRoot actionRoot=root;
        return new View.OnClickListener(){@Override public void onClick(View view){
            if(LayoutPolicy.canDispatchMountedAction(authForeground,actionRoot==root,view.isAttachedToWindow(),session)){
                animateNext=true;pageNavigationRequested=reviewPageControl;
                try{nativeAction(session,action,ordinaryActionValue());}
                finally{animateNext=false;pageNavigationRequested=false;}
            }
        }};
    }
    private void clearPrivateMetadataInput(){
        if(input==null||!(LayoutPolicy.privateDraftInput(displayedTitle)
                ||LayoutPolicy.credentialTargetInput(displayedTitle)||LayoutPolicy.providerProfileInput(displayedTitle)))return;
        try{input.getText().clear();}catch(RuntimeException ignored){}
        try{input.setText("");}catch(RuntimeException ignored){}
    }

    private String ordinaryActionValue(){
        // Defense in depth: no generic JNI action may read a pairing field or
        // accidentally retained ordinary input on any relay enrollment screen.
        if(relayFieldTicket!=null||LayoutPolicy.relayEnrollmentReviewScreen(displayedTitle)
                ||LayoutPolicy.relayEnrollmentReviewScreen(pendingTitle))return "";
        if(input==null)return "";
        android.text.Editable text=input.getText();
        boolean target=LayoutPolicy.credentialTargetInput(displayedTitle);
        boolean draft=LayoutPolicy.privateDraftInput(displayedTitle);
        boolean provider=LayoutPolicy.providerProfileInput(displayedTitle);
        if((target&&CredentialWorkerPolicy.looksCredentialLikeTarget(text))
                ||(draft&&PrivateDraftInputPolicy.looksCredentialLikeMetadata(text))
                ||(provider&&PrivateDraftInputPolicy.looksCredentialLikeProviderName(text))
                ||(LayoutPolicy.providerProfileLabelInput(displayedTitle)
                    &&PrivateDraftInputPolicy.looksCredentialLikeProviderProfileLabel(text))){
            // Never turn a known token-shaped metadata paste into a generic JNI String.
            try{text.clear();input.setText("");}catch(RuntimeException ignored){}
            Toast.makeText(this,provider?"Enter a nonsecret profile label or agent name only. Provider keys are not accepted."
                     :LayoutPolicy.bridgeObservationDraft(displayedTitle)?"Do not enter credentials in bridge metadata."
                    :LayoutPolicy.collaborationDraftInput(displayedTitle)?"Do not enter credentials in collaboration messages.":draft?"Do not enter credentials in commit details."
                    :"Enter only the repository owner/name; use the masked token field after review.",
                    Toast.LENGTH_LONG).show();
            return "";
        }
        return text.toString();
    }
    private void addRow(int action,String title,String detail,String badge) {
        metricRow=null;metricCount=0;
        // TextView and compound layout retain standard talkback semantics; a single
        // native Button is the actionable row, with title and metadata on separate lines.
        Button row=new Button(this);row.setAllCaps(false);
        String description=title+"\n"+detail+"\n"+badge;
        SpannableString styled=new SpannableString(description);
        if(!title.isEmpty()){
            styled.setSpan(new StyleSpan(Typeface.BOLD),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            styled.setSpan(new RelativeSizeSpan(1.12f),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        styled.setSpan(new ForegroundColorSpan(secondary),title.length()+1,description.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        int badgeStart=title.length()+detail.length()+2;
        if(badgeStart<description.length()){
            styled.setSpan(new ForegroundColorSpan(badge.equals("Recovery")||badge.equals("Interrupted")?(dark?0xffffb29b:0xff943b29):accent),badgeStart,description.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            styled.setSpan(new RelativeSizeSpan(.82f),badgeStart,description.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        row.setText(styled);
        row.setTextSize(15);row.setTextColor(foreground);row.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        row.setTypeface(Typeface.create("sans-serif",Typeface.NORMAL));row.setPadding(badge.equals("Interrupted")?dp(12):0,dp(12),dp(8),dp(12));
        row.setMinHeight(dp(76));row.setMinimumHeight(dp(76));row.setMaxLines(Integer.MAX_VALUE);
        row.setBackground(interactive(badge.equals("Interrupted")?panel:bg,0,6));row.setMinWidth(0);row.setMinimumWidth(0);row.setBackgroundTintList(null);
        if(fontScale<=1.4f&&bodyWidthDp>=320){
            row.setCompoundDrawablesRelativeWithIntrinsicBounds(null,null,new RescueIcon("chevron",secondary,20),null);
            row.setCompoundDrawablePadding(dp(8));
        }
        LinearLayout.LayoutParams r=new LinearLayout.LayoutParams(-1,-2);r.topMargin=dp(2);
        row.setOnClickListener(click(action));content.addView(row,r);divider(content);
    }
    /** Whole-edit UTF-8 budget: reject the edit, never silently clip commit metadata. */
    private InputFilter privateDraftFilter(final String title){
        final int cap=PrivateDraftInputPolicy.byteCap(pendingTitle,title);
        final boolean provider=LayoutPolicy.providerProfileInput(pendingTitle);
        final boolean profile=LayoutPolicy.providerProfileLabelInput(pendingTitle);
        return new InputFilter(){@Override public CharSequence filter(CharSequence source,int start,int end,
                Spanned dest,int dstart,int dend){
            if(profile?PrivateDraftInputPolicy.fitsProviderProfileLabelReplacement(dest,dstart,dend,source,start,end,cap)
                    :provider?PrivateDraftInputPolicy.fitsProviderNameReplacement(dest,dstart,dend,source,start,end,cap)
                    :PrivateDraftInputPolicy.fitsReplacement(dest,dstart,dend,source,start,end,cap))return null;
            Toast.makeText(RescueActivity.this,profile?"Enter a nonsecret ASCII profile label within 64 bytes; edit not inserted."
                    :provider?"Enter a nonsecret display name within the field limit; edit not inserted."
                    :"Input exceeds the reviewed field limit or is invalid; edit not inserted.",
                    Toast.LENGTH_SHORT).show();
            return dest.subSequence(dstart,dend);
        }};
    }

    private void configurePrivateMetadataInput(EditText field){
        field.setSaveEnabled(false);field.setSaveFromParentEnabled(false);field.setFreezesText(false);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        if(Build.VERSION.SDK_INT>=29)field.setImportantForContentCapture(View.IMPORTANT_FOR_CONTENT_CAPTURE_NO);
    }

    private void addInput(String title,String value,boolean numeric) {
        if(!LayoutPolicy.ordinaryInputAllowed(pendingTitle,title,numeric,false))return;
        metricRow=null;metricCount=0;space(content,14);
        TextView fieldLabel=label(title,14,secondary,true);
        input=new EditText(this);input.setId(View.generateViewId());input.setSingleLine(true);
        final boolean privateDraft=LayoutPolicy.privateDraftInput(pendingTitle);
        if(privateDraft||LayoutPolicy.providerProfileInput(pendingTitle))
            input.setFilters(new InputFilter[]{privateDraftFilter(title)});
        else input.setFilters(new InputFilter[]{new InputFilter(){
            @Override public CharSequence filter(CharSequence source,int start,int end,Spanned dest,int dstart,int dend){
                if(dest.length()-(dend-dstart)+(end-start)>1024){
                    Toast.makeText(RescueActivity.this,"Input too long; text was not inserted",Toast.LENGTH_SHORT).show();
                    return dest.subSequence(dstart,dend);
                }return null;
            }
        }});
        boolean exactPrivate=LayoutPolicy.exactPrivateInput(pendingTitle);
        boolean privateInput=exactPrivate||root.isProtected();
        if(privateInput)configurePrivateMetadataInput(input);
        input.setInputType(numeric?InputType.TYPE_CLASS_NUMBER:InputType.TYPE_CLASS_TEXT
                |(privateInput?InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                :"GitHub owner/repository".equals(title)?InputType.TYPE_TEXT_VARIATION_URI:InputType.TYPE_TEXT_FLAG_CAP_SENTENCES));
        input.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_DONE
                |(privateInput?(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING|EditorInfo.IME_FLAG_NO_EXTRACT_UI):0));
        input.setTextColor(foreground);input.setHintTextColor(secondary);input.setBackground(interactive(panel,border,6));
        input.setTextSize(17);input.setText(LayoutPolicy.providerProfileInput(pendingTitle)?""
                :exactPrivate&&retainedInputDraft!=null?retainedInputDraft:value);
        retainedInputDraft=null;input.setHint(numeric&&!privateDraft?"0–100":title);
        input.setMinHeight(dp(56));input.setPadding(dp(14),dp(12),dp(14),dp(12));
        fieldLabel.setLabelFor(input.getId());
        content.addView(fieldLabel,new LinearLayout.LayoutParams(-1,-2));space(content,8);
        content.addView(input,new LinearLayout.LayoutParams(-1,-2));space(content,14);
    }
    private void addContextInput(String title,String value){
        if(!LayoutPolicy.ordinaryInputAllowed(pendingTitle,title,false,true))return;
        TextView field=label(title,15,foreground,true);space(content,12);content.addView(field);space(content,8);
        input=new EditText(this);input.setId(View.generateViewId());field.setLabelFor(input.getId());
        boolean privateDraft=LayoutPolicy.privateDraftInput(pendingTitle);
        boolean privateInput=privateDraft||root.isProtected();
        if(privateInput)configurePrivateMetadataInput(input);
        input.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE
                |(privateInput?InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS:InputType.TYPE_TEXT_FLAG_CAP_SENTENCES));
        if(privateInput)input.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING|EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        input.setSingleLine(false);input.setMinLines(4);input.setMaxLines(8);input.setGravity(Gravity.TOP|Gravity.START);
        if(privateDraft){
            input.setHorizontallyScrolling(false);
            input.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);
            input.setHyphenationFrequency(android.text.Layout.HYPHENATION_FREQUENCY_NONE);
            input.setFilters(new InputFilter[]{privateDraftFilter(title)});
        }else input.setFilters(new InputFilter[]{new InputFilter.LengthFilter(4096)});
        input.setTextColor(foreground);input.setHintTextColor(secondary);input.setTextSize(16);input.setText(value);
        input.setBackground(interactive(panel,border,8));input.setPadding(dp(14),dp(12),dp(14),dp(12));
        content.addView(input,new LinearLayout.LayoutParams(-1,-2));space(content,10);
    }
    private void addButton(int action,String title,boolean primary) {
        metricRow=null;metricCount=0;
        Button button=new Button(this);button.setAllCaps(false);button.setText(title);button.setTextSize(15);
        button.setTextColor(primary?onAccent:foreground);button.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        button.setSingleLine(false);button.setMaxLines(Integer.MAX_VALUE);button.setCompoundDrawablePadding(dp(12));button.setMinHeight(dp(54));button.setMinimumHeight(dp(54));button.setPadding(dp(16),dp(11),dp(16),dp(11));
        button.setBackground(interactive(primary?accent:bg,primary?0:border,9));button.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);if(primary&&fontScale<=1.4f)button.setCompoundDrawablesRelativeWithIntrinsicBounds(null,null,new RescueIcon("arrow",onAccent,20),null);button.setMinWidth(0);button.setMinimumWidth(0);button.setBackgroundTintList(null);
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);p.topMargin=dp(10);
        button.setOnClickListener(click(action,LayoutPolicy.reviewPageButton(pendingTitle,title)));content.addView(button,p);
    }
    private void addToolbarAction(int action,String title) {
        Button button=new Button(this);button.setAllCaps(false);button.setText("");button.setContentDescription(title);
        button.setMinHeight(dp(48));button.setMinimumHeight(dp(48));button.setPadding(dp(10),dp(10),dp(10),dp(10));
        button.setGravity(Gravity.CENTER);button.setBackground(interactive(bg,0,8));button.setBackgroundTintList(null);
        button.setMinWidth(0);button.setMinimumWidth(0);button.setCompoundDrawablesWithIntrinsicBounds(null,new RescueIcon(title,foreground,23),null,null);
        button.setOnClickListener(click(action));
        toolbar.addView(button,new LinearLayout.LayoutParams(dp(48),dp(48)));
    }

    private int[] statusColors() {
        return dark?new int[]{0xff8996a6,0xff89bff6,0xffffc281,0xffa4e5bb,0xffee958f,0xffb8a4e1}
            :new int[]{0xff65727c,0xff2e65ad,0xff9a5916,0xff28754b,0xffaa4941,0xff7055a4};
    }
    private void addWorkload(String csv) {
        metricRow=null;metricCount=0;
        String[] raw=csv.split(",");
        if(raw.length!=6)return;
        int[] counts=new int[6];int total=0;
        try{for(int i=0;i<6;i++){counts[i]=Integer.parseInt(raw[i]);if(counts[i]<0||counts[i]>4096)return;total+=counts[i];}}
        catch(NumberFormatException invalid){return;}
        String[] names={"Pending","Running","Interrupted","Completed","Failed","Cancelled"};int[] colors=statusColors();
        LinearLayout card=vertical();card.setPadding(0,dp(12),0,dp(12));divider(card);
        card.addView(label(total+" recorded task"+(total==1?"":"s"),16,foreground,true),new LinearLayout.LayoutParams(-1,-2));space(card,10);
        LinearLayout bar=new LinearLayout(this);bar.setBackground(surface(mutedPanel,0,6));bar.setClipToOutline(true);
        if(total>0){for(int i=0;i<6;i++){if(counts[i]>0){View segment=new View(this);segment.setBackgroundColor(colors[i]);bar.addView(segment,new LinearLayout.LayoutParams(0,-1,counts[i]));}}}
        bar.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);card.addView(bar,new LinearLayout.LayoutParams(-1,dp(10)));
        space(card,12);
        LinearLayout pair=null;int columns=LayoutPolicy.legendColumns(bodyWidthDp,fontScale);
        int visible=0;
        for(int i=0;i<6;i++){
            if(counts[i]==0)continue;
            if(visible%columns==0){pair=new LinearLayout(this);pair.setPadding(0,dp(4),0,dp(4));card.addView(pair,new LinearLayout.LayoutParams(-1,-2));}
            LinearLayout cell=new LinearLayout(this);cell.setGravity(Gravity.CENTER_VERTICAL);
            View dot=new View(this);dot.setBackground(surface(colors[i],0,3));dot.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            cell.addView(dot,new LinearLayout.LayoutParams(dp(8),dp(8)));
            TextView legend=label(names[i]+" "+counts[i],13,foreground,false);legend.setPaddingRelative(dp(7),0,dp(6),0);
            cell.addView(legend,new LinearLayout.LayoutParams(0,-2,1));
            pair.addView(cell,new LinearLayout.LayoutParams(0,-2,1));visible++;
        }
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);params.topMargin=dp(6);
        content.addView(card,params);space(content,4);
    }

    private void addEvent(String title,String detail,String sequence){
        metricRow=null;metricCount=0;
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.TOP);row.setPadding(0,dp(12),0,dp(12));
        android.widget.ImageView icon=new android.widget.ImageView(this);icon.setImageDrawable(new RescueIcon("event",accent,20));
        icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);row.addView(icon,new LinearLayout.LayoutParams(dp(28),dp(28)));
        LinearLayout body=vertical();body.setPadding(dp(8),0,dp(8),0);body.addView(label(title,15,foreground,true));body.addView(label(detail,13,secondary,false));
        row.addView(body,new LinearLayout.LayoutParams(0,-2,1));
        TextView number=label(sequence,11,secondary,false);number.setMaxWidth(dp(90));number.setTypeface(Typeface.create("monospace",Typeface.NORMAL));row.addView(number);
        content.addView(row,new LinearLayout.LayoutParams(-1,-2));divider(content);
    }

    /** Original one-weight vector icon family. Standard button owns semantics. */
    private final class RescueIcon extends Drawable {
        private final String name;private final int color,size;
        private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
        RescueIcon(String n,int c,int d){name=n;color=c;size=dp(d);}
        @Override public int getIntrinsicWidth(){return size;}
        @Override public int getIntrinsicHeight(){return size;}
        @Override public void setAlpha(int alpha){p.setAlpha(alpha);}
        @Override public void setColorFilter(ColorFilter f){p.setColorFilter(f);}
        @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
        private void line(Canvas c,float a,float b,float x,float y){c.drawLine(a,b,x,y,p);}
        @Override public void draw(Canvas c){
            int save=c.save();c.translate(getBounds().left,getBounds().top);c.scale(getBounds().width()/24f,getBounds().height()/24f);
            p.setColor(color);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(1.65f);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);
            switch(name){
                case "brand":
                    p.setStrokeWidth(2.9f);line(c,4,21,10,11);line(c,14,8,20,2);
                    p.setStrokeWidth(1.5f);line(c,10,11,15,14);line(c,9,8,14,8);break;
                case "Overview":
                    Path home=new Path();home.moveTo(3,11);home.lineTo(12,3);home.lineTo(21,11);home.lineTo(21,21);home.lineTo(3,21);home.close();c.drawPath(home,p);break;
                case "Tasks":
                    c.drawRoundRect(new RectF(4,3,20,21),2,2,p);line(c,8,8,10,10);line(c,10,10,14,6);line(c,8,15,16,15);break;
                case "Agents":
                    c.drawCircle(12,6.5f,3,p);c.drawRoundRect(new RectF(5,12,19,21),3,3,p);line(c,2,9,5,9);line(c,19,9,22,9);break;
                case "Memory":
                    c.drawRoundRect(new RectF(5,3,19,21),2,2,p);line(c,9,8,15,8);line(c,9,12,15,12);line(c,9,16,13,16);break;
                case "Projects":
                    Path folder=new Path();folder.moveTo(3,6);folder.lineTo(10,6);folder.lineTo(13,9);folder.lineTo(21,9);folder.lineTo(21,20);folder.lineTo(3,20);folder.close();c.drawPath(folder,p);break;
                case "Settings":
                    line(c,4,6,20,6);line(c,4,12,20,12);line(c,4,18,20,18);
                    p.setStyle(Paint.Style.FILL);p.setColor(panel);c.drawCircle(9,6,3,p);c.drawCircle(16,12,3,p);c.drawCircle(12,18,3,p);
                    p.setStyle(Paint.Style.STROKE);p.setColor(color);c.drawCircle(9,6,3,p);c.drawCircle(16,12,3,p);c.drawCircle(12,18,3,p);break;
                case "arrow":line(c,4,12,20,12);line(c,15,7,20,12);line(c,20,12,15,17);break;
                case "chevron":line(c,9,6,15,12);line(c,15,12,9,18);break;
                default:c.drawCircle(12,12,6,p);c.drawCircle(12,12,1.5f,p);break;
            }
            c.restoreToCount(save);
        }
    }
    /** Native, accessible stitch rail. Visual marker is decorative. */
    private void addStep(String title,String detail,boolean completed,boolean active) {
        metricRow=null;metricCount=0;
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.TOP);
        View stitch=new View(this) {
            private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
            @Override protected void onDraw(Canvas canvas) {
                super.onDraw(canvas);
                float x=getWidth()/2f,y=dp(11),r=dp(6);
                paint.setColor(border);paint.setStrokeWidth(dp(1.5f));paint.setStyle(Paint.Style.STROKE);
                canvas.drawLine(x,0,x,getHeight(),paint);
                paint.setColor(bg);paint.setStyle(Paint.Style.FILL);canvas.drawCircle(x,y,r+dp(2),paint);
                paint.setColor(completed||active?accent:secondary);
                paint.setStyle(completed?Paint.Style.FILL:Paint.Style.STROKE);paint.setStrokeWidth(dp(active?2.5f:1.5f));
                canvas.drawCircle(x,y,r,paint);
            }
        };
        stitch.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        row.addView(stitch,new LinearLayout.LayoutParams(dp(22),-1));
        LinearLayout body=vertical();body.setPadding(dp(11),0,0,dp(16));
        TextView heading=label(title,16,foreground,true);
        heading.setContentDescription(title+(completed?", completed":active?", current step":", not completed"));
        body.addView(heading,new LinearLayout.LayoutParams(-1,-2));space(body,5);
        body.addView(label(detail,14,secondary,false),new LinearLayout.LayoutParams(-1,-2));
        row.addView(body,new LinearLayout.LayoutParams(0,-2,1));content.addView(row,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addCheck(int action,String title,boolean selected){
        android.widget.CheckBox option=new android.widget.CheckBox(this);
        option.setText(title);option.setTextColor(foreground);option.setTextSize(15);option.setChecked(selected);
        option.setMinHeight(dp(56));option.setPadding(dp(10),dp(8),dp(10),dp(8));
        option.setButtonTintList(ColorStateList.valueOf(selected?accent:secondary));
        option.setBackground(interactive(selected?mutedPanel:bg,0,8));option.setOnClickListener(click(action));
        content.addView(option,new LinearLayout.LayoutParams(-1,-2));divider(content);
    }
    private void addProgress(int value){
        LinearLayout row=vertical();row.setPadding(0,dp(12),0,dp(12));
        row.addView(label("Reported progress",14,foreground,true));
        if(value<0){row.addView(label("Not reported",14,secondary,false));}
        else{
            space(row,6);row.addView(label(value+"% · local estimate",17,accent,true));space(row,8);
            android.widget.ProgressBar bar=new android.widget.ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);
            bar.setMax(100);bar.setProgress(Math.min(100,value));bar.setProgressTintList(ColorStateList.valueOf(accent));
            bar.setProgressBackgroundTintList(ColorStateList.valueOf(mutedPanel));bar.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            row.addView(bar,new LinearLayout.LayoutParams(-1,dp(8)));
        }
        content.addView(row,new LinearLayout.LayoutParams(-1,-2));divider(content);
    }
    private void addChoice(int action,String title,boolean selected){
        android.widget.RadioButton option=new android.widget.RadioButton(this);
        option.setText(title);option.setTextColor(foreground);option.setTextSize(16);option.setChecked(selected);
        option.setMinHeight(dp(52));option.setPadding(dp(8),dp(6),dp(8),dp(6));
        option.setButtonTintList(ColorStateList.valueOf(selected?accent:secondary));
        option.setBackground(interactive(selected?mutedPanel:bg,0,8));
        option.setOnClickListener(click(action));content.addView(option,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addFocusRow(String title,String detail,String badge) {
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(surface(panel,0,8));row.setPadding(dp(12),dp(10),dp(12),dp(10));
        TextView state=label(title,16,title.equals("Interrupted")?(dark?0xffffb29b:0xff943b29):accent,true);
        state.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        LinearLayout body=vertical();body.addView(label(badge,12,secondary,false));space(body,4);body.addView(state);
        if(!detail.isEmpty())body.addView(label(detail,13,secondary,false));
        row.addView(body,new LinearLayout.LayoutParams(-1,-2));
        content.addView(row,new LinearLayout.LayoutParams(-1,-2));space(content,8);
        feedbackTarget=row;
    }
    private void addInfoRow(String title,String detail,String badge) {
        metricRow=null;metricCount=0;
        if(detail.startsWith("Workspace · revision ")){
            LinearLayout row=vertical();row.setPadding(dp(14),dp(12),dp(14),dp(12));row.setBackground(surface(panel,0,8));
            TextView name=label(title,15,foreground,true);
            String metadata=badge+" · "+detail.substring("Workspace · ".length());
            if(fontScale<=1.3f&&bodyWidthDp>=360&&title.length()<26){
                LinearLayout line=new LinearLayout(this);line.setGravity(Gravity.CENTER_VERTICAL);
                line.addView(name,new LinearLayout.LayoutParams(0,-2,1));
                TextView meta=label(metadata,12,secondary,false);meta.setPaddingRelative(dp(8),0,0,0);line.addView(meta);row.addView(line);
            }else{row.addView(name);space(row,5);row.addView(label(metadata,13,secondary,false));}
            content.addView(row,new LinearLayout.LayoutParams(-1,-2));space(content,10);

        }else divideInfoRow(title,detail,badge);
    }
    private void divideInfoRow(String title,String detail,String badge) {
        divider(content);space(content,11);
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.TOP);boolean stacked=fontScale>1.3f||bodyWidthDp<340;row.setOrientation(stacked?LinearLayout.VERTICAL:LinearLayout.HORIZONTAL);
        LinearLayout body=vertical();body.addView(label(title,15,foreground,true));
        if(!detail.isEmpty()){space(body,4);body.addView(label(detail,13,secondary,false));}
        row.addView(body,stacked?new LinearLayout.LayoutParams(-1,-2):new LinearLayout.LayoutParams(0,-2,1));
        if(!badge.isEmpty()){TextView status=label(badge,13,accent,true);status.setPaddingRelative(stacked?0:dp(10),stacked?dp(5):0,0,0);if(!stacked)status.setMaxWidth(dp(110));row.addView(status,new LinearLayout.LayoutParams(-2,-2));}
        content.addView(row,new LinearLayout.LayoutParams(-1,-2));space(content,9);
    }
    private void addNav(int action,String title,boolean selected) {
        nav.setVisibility(View.VISIBLE);
        Button item=new Button(this);item.setAllCaps(false);item.setText(title);item.setTextSize(12);
        item.setTextColor(selected?accent:secondary);item.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        item.setMinHeight(dp(56));item.setMinimumHeight(dp(56));item.setMinWidth(0);item.setMinimumWidth(0);item.setPadding(dp(4),dp(6),dp(4),dp(6));
        item.setGravity(Gravity.CENTER);item.setBackground(interactive(selected?mutedPanel:bg,0,6));
        item.setCompoundDrawablesWithIntrinsicBounds(null,new RescueIcon(title,selected?accent:secondary,21),null,null);item.setCompoundDrawablePadding(dp(4));item.setBackgroundTintList(null);
        item.setSelected(selected);item.setOnClickListener(click(action));
        navItems.add(item);
    }
}
