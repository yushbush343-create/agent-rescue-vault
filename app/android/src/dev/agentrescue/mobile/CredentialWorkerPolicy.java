package dev.agentrescue.mobile;

import java.util.Arrays;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Main-thread review gate plus one-shot background work ownership. This class
 * performs no I/O, creates no account/state, and never stores credentials
 * persistently. The future caller must also acquire the application's shared
 * network reservation and use Rust's typed authorization boundary.
 */
final class CredentialWorkerPolicy {
    private static final int MAX_USERNAME_BYTES=39;
    private static final AtomicReference<Task> worker=new AtomicReference<>();
    enum Purpose { REF_DISCOVERY, SHALLOW_TREE, NOTE_READ }

    /** Exact immutable target/purpose shown for review; no credential fields. */
    static final class Review {
        final long session,request;
        final String owner,repo,branch,reviewedOid,path,blobId;
        final Purpose purpose;
        private Review(long session,long request,String owner,String repo,Purpose purpose,
                String branch,String reviewedOid,String path,String blobId){
            this.session=session;this.request=request;this.owner=owner;this.repo=repo;
            this.purpose=purpose;this.branch=branch;this.reviewedOid=reviewedOid;
            this.path=path;this.blobId=blobId;
        }
        /** Exact dedicated renderer contract: only two authenticated read purposes. */
        static Review fromRenderer(long session,long request,String owner,String repo,String branch,
                String oid,int purpose){
            if(purpose==1&&"".equals(branch)&&"".equals(oid))return refs(session,request,owner,repo);
            if(purpose==2)return tree(session,request,owner,repo,branch,oid);
            return null;
        }
        int wirePurpose(){
            switch(purpose){
                case REF_DISCOVERY:return 1;
                case SHALLOW_TREE:return 2;
                default:throw new IllegalStateException("Unsupported credential purpose");
            }
        }
        static Review refs(long session,long request,String owner,String repo){
            if(!validTarget(session,request,owner,repo))return null;
            return new Review(session,request,owner,repo,Purpose.REF_DISCOVERY,"","","","");
        }
        static Review tree(long session,long request,String owner,String repo,String branch,String oid){
            if(!validTarget(session,request,owner,repo)||!validBranch(branch)||oid==null
                    ||!validOid(oid))return null;
            return new Review(session,request,owner,repo,Purpose.SHALLOW_TREE,branch,oid,"","");
        }
        // Separate entry point; the legacy numeric purpose ABI cannot select a note.
        static Review note(long session,long request,String owner,String repo,String branch,String oid,
                String path,String blobId){
            if(!validTarget(session,request,owner,repo)||!validBranch(branch)||!validOid(oid)
                    ||!validOid(blobId)||!validMarkdownPath(path))return null;
            return new Review(session,request,owner,repo,Purpose.NOTE_READ,branch,oid,path,blobId);
        }
        private static boolean validOid(String oid){
            return oid!=null&&oid.matches("[0-9a-f]{40}")&&!oid.matches("0{40}");
        }
        // Same core label restrictions, no SAF depth policy and never a filesystem path.
        private static boolean validMarkdownPath(String path){
            if(path==null||path.length()>256||path.getBytes(StandardCharsets.UTF_8).length>256
                    ||!path.endsWith(".md"))return false;
            for(String part:path.split("/",-1)){
                if(part.isEmpty()||part.startsWith(".")||edgeSpace(part.codePointAt(0))
                        ||edgeSpace(part.codePointBefore(part.length())))return false;
                for(int i=0;i<part.length();){
                    int c=part.codePointAt(i);i+=Character.charCount(c);
                    if(Character.isISOControl(c)||(c>=0xd800&&c<=0xdfff)
                            ||"\\:[]|#?*<>\"".indexOf(c)>=0
                            ||c==0x061c||c==0x200e||c==0x200f
                            ||(c>=0x202a&&c<=0x202e)||(c>=0x2066&&c<=0x2069))return false;
                }
            }
            return true;
        }
        private static boolean edgeSpace(int c){
            return Character.isSpaceChar(c)||(c>=9&&c<=13)||c==0x85;
        }
        private static boolean validTarget(long session,long request,String owner,String repo){
            return session>0&&request>0&&component(owner)&&component(repo);
        }
        private static boolean component(String value){
            return value!=null&&value.matches("[A-Za-z0-9_.-]{1,100}")&&!value.startsWith(".")
                    &&!value.endsWith(".git")&&!value.contains("..")&&!credentialShaped(value);
        }
        // Conservative prefix guard against accidental GitHub token paste in
        // destination labels, not a scanner or authentication proof.
        private static boolean credentialShaped(String component){
            for(String prefix:new String[]{"ghp_","gho_","ghu_","ghs_","ghr_","github_pat_"})
                if(component.regionMatches(true,0,prefix,0,prefix.length()))return true;
            return false;
        }
        // Early input-shape checks only. Rust's validated Git ref type is authoritative.
        private static boolean validBranch(String value){
            if(value==null||value.isEmpty()||value.length()>245||value.startsWith("/")||value.endsWith("/")
                    ||value.endsWith(".")||value.contains("..")||value.contains("@{"))return false;
            for(String part:value.split("/",-1))
                if(part.isEmpty()||part.startsWith(".")||part.endsWith(".lock")||credentialShaped(part))return false;
            for(int i=0;i<value.length();i++){
                char c=value.charAt(i);
                if(c<0x21||c>0x7e||"~^:?*[\\".indexOf(c)>=0)return false;
            }
            return true;
        }
    }

    /** Conservative accidental-token-paste guard for generic target input, without String conversion. */
    static boolean looksCredentialLikeTarget(CharSequence value){
        if(value==null)return false;
        String[] prefixes={"ghp_","gho_","ghu_","ghs_","ghr_","github_pat_"};
        int length=value.length();
        for(int i=0;i<length;i++){
            for(String prefix:prefixes){
                if(length-i<prefix.length())continue;
                boolean equal=true;
                for(int n=0;n<prefix.length();n++){
                    char c=value.charAt(i+n);
                    if(c>='A'&&c<='Z')c=(char)(c+('a'-'A'));
                    if(c!=prefix.charAt(n)){equal=false;break;}
                }
                if(equal)return true;
            }
        }
        return false;
    }

    interface Operation {
        /** One synchronous Rust worker call; never log, copy for later or retain credentials. */
        boolean run(Review review,byte[] username,byte[] token);
    }

    static final class Task {
        private final Review review;
        private byte[] username,token;
        // State 0 queued, 1 running, 2 completed/abandoned.
        private int state,result=2;
        private boolean discarded;
        private Task(Review review,byte[] username,byte[] token){
            this.review=review;this.username=username;this.token=token;
        }

        /** Called off main thread exactly once after successful reservation. */
        void run(Operation operation){
            final byte[] userBytes,tokenBytes;
            synchronized(this){
                if(state!=0||discarded)return;
                state=1;userBytes=username;tokenBytes=token;username=null;token=null;
            }
            int outcome=2;
            try{
                if(operation!=null&&operation.run(review,userBytes,tokenBytes))outcome=1;
            }catch(RuntimeException ignored){
                // Third-party exception text may contain a credential.
            }finally{
                wipe(userBytes);wipe(tokenBytes);
                synchronized(this){
                    result=outcome;state=2;
                    worker.compareAndSet(this,null);
                }
            }
        }

        /** Queued credentials are wiped now; in-flight bytes belong to the worker until finally. */
        private synchronized boolean cancel(){
            discarded=true;
            if(state==0){
                wipe(username);wipe(token);username=null;token=null;state=2;
                worker.compareAndSet(this,null);
            }
            return state==2;
        }

        private synchronized boolean done(){return state==2;}
        private synchronized int deliveryStatus(){return discarded?0:result;}
    }

    private long ownerSession,lastRequest;
    private Review pending;
    private Task active;

    static boolean workerBusy(){return worker.get()!=null;}
    boolean busy(){return pending!=null||active!=null;}

    /** Called only after user reviewed the exact operation and chose credential entry. */
    boolean begin(Review reviewed){
        if(reviewed==null||busy()||reviewed.request<=lastRequest
                ||(ownerSession!=0&&ownerSession!=reviewed.session))return false;
        ownerSession=reviewed.session;lastRequest=reviewed.request;pending=reviewed;
        return true;
    }

    /**
     * Called synchronously on the explicit masked-field submit. The caller
     * must clear both editables in finally and schedule the returned Task
     * immediately, or call discard if scheduling fails. Wrong review objects
     * cannot consume a current entry; matching attempts are one shot.
     */
    Task submit(Review reviewed,CharSequence enteredUsername,CharSequence enteredToken){
        if(reviewed==null||reviewed!=pending)return null;
        pending=null;
        byte[] username=null,token=null;
        boolean reserved=false;
        try{
            username=copyAscii(enteredUsername,MAX_USERNAME_BYTES,false);
            if(username==null)return null;
            token=copyAscii(enteredToken,CredentialEntryPolicy.MAX_BYTES,true);
            if(token==null)return null;
            Task task=new Task(reviewed,username,token);
            if(!worker.compareAndSet(null,task))return null;
            reserved=true;active=task;return task;
        }catch(RuntimeException failed){
            return null;
        }finally{
            if(!reserved){wipe(username);wipe(token);}
        }
    }

    /** Suppress old completion on cancel, background, rotation or destruction. */
    void discard(){
        pending=null;
        if(active!=null&&active.cancel())active=null;
    }

    /** A stale view's discard must not cancel a newly reviewed request. */
    void discard(Review reviewed){
        if(reviewed!=null&&(pending==reviewed||(active!=null&&active.review==reviewed)))discard();
    }

    /** Main-thread callback gate: 1 success, 2 failure, 0 no delivery. */
    int complete(Task task,long session,long request){
        if(task==null||task!=active||task.review.session!=session||task.review.request!=request||!task.done())return 0;
        active=null;
        return task.deliveryStatus();
    }

    private static byte[] copyAscii(CharSequence value,int max,boolean underscore){
        if(value==null)return null;
        int count=value.length();
        if(count<1||count>max)return null;
        byte[] bytes=new byte[count];
        boolean valid=false;
        try{
            for(int i=0;i<count;i++){
                char c=value.charAt(i);
                if(!((c>='A'&&c<='Z')||(c>='a'&&c<='z')||(c>='0'&&c<='9')
                        ||c=='-'||(underscore&&c=='_')))return null;
                bytes[i]=(byte)c;
            }
            valid=true;return bytes;
        }finally{
            if(!valid)wipe(bytes);
        }
    }

    private static void wipe(byte[] bytes){if(bytes!=null)Arrays.fill(bytes,(byte)0);}
}
