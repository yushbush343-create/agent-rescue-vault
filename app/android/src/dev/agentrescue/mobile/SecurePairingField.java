package dev.agentrescue.mobile;

import android.content.Context;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.Spanned;
import android.text.method.PasswordTransformationMethod;
import android.view.ActionMode;
import android.view.DragEvent;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputContentInfo;
import android.view.textclassifier.TextClassifier;
import android.widget.EditText;

/** A dedicated masked, ephemeral field. No String conversion or generic action. */
final class SecurePairingField {
    /** Dedicated view refuses framework copy/cut/paste/share/selection commands,
     * drag input and IME context-menu calls. This does not claim isolation from
     * the user's configured keyboard or malicious accessibility service. */
    static final class Entry extends EditText {
        Entry(Context context){super(context);}
        @Override public boolean onTextContextMenuItem(int id){return false;}
        @Override public boolean onKeyShortcut(int keyCode,KeyEvent event){return true;}
        @Override public boolean onKeyDown(int keyCode,KeyEvent event){
            if((event.isCtrlPressed()||event.isMetaPressed())
                    &&(keyCode==KeyEvent.KEYCODE_C||keyCode==KeyEvent.KEYCODE_X||keyCode==KeyEvent.KEYCODE_V
                    ||keyCode==KeyEvent.KEYCODE_A||keyCode==KeyEvent.KEYCODE_INSERT))return true;
            if(event.isShiftPressed()&&keyCode==KeyEvent.KEYCODE_INSERT)return true;
            return super.onKeyDown(keyCode,event);
        }
        @Override public boolean onDragEvent(DragEvent event){return false;}
        @Override public InputConnection onCreateInputConnection(EditorInfo attrs){
            InputConnection base=super.onCreateInputConnection(attrs);
            if(base==null)return null;
            return new InputConnectionWrapper(base,false){
                @Override public boolean performContextMenuAction(int id){return false;}
                @Override public boolean commitContent(InputContentInfo info,int flags,Bundle opts){return false;}
            };
        }
    }
    private Entry field;
    private final int size;
    SecurePairingField(Window window,Entry field,int size){
        if(window==null||field==null||(size!=32&&size!=64))throw new IllegalArgumentException("Pairing field unavailable");
        this.field=field;this.size=size;
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        field.setSingleLine(true);
        field.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        field.setTransformationMethod(PasswordTransformationMethod.getInstance());
        field.setImeOptions(EditorInfo.IME_ACTION_DONE|EditorInfo.IME_FLAG_FORCE_ASCII
                |EditorInfo.IME_FLAG_NO_EXTRACT_UI|EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        field.setFreezesText(false);
        field.setSaveEnabled(false);field.setSaveFromParentEnabled(false);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        if(Build.VERSION.SDK_INT>=29)field.setImportantForContentCapture(View.IMPORTANT_FOR_CONTENT_CAPTURE_NO);
        field.setLongClickable(false);
        field.setTextIsSelectable(false);
        field.setTextClassifier(TextClassifier.NO_OP);
        ActionMode.Callback rejectActions=new ActionMode.Callback(){
            public boolean onCreateActionMode(ActionMode mode,Menu menu){return false;}
            public boolean onPrepareActionMode(ActionMode mode,Menu menu){return false;}
            public boolean onActionItemClicked(ActionMode mode,MenuItem item){return true;}
            public void onDestroyActionMode(ActionMode mode){}
        };
        field.setCustomSelectionActionModeCallback(rejectActions);
        field.setCustomInsertionActionModeCallback(rejectActions);
        field.setFilters(new InputFilter[]{new InputFilter(){public CharSequence filter(CharSequence source,int start,int end,Spanned dest,int dstart,int dend){
            if(dest.length()-(dend-dstart)+(end-start)>size)return "";
            for(int i=start;i<end;i++){
                char ch=source.charAt(i);
                if(!((ch>='0'&&ch<='9')||(ch>='a'&&ch<='f')))return "";
            }
            return null;
        }}});
        if(!clear(field))throw new IllegalStateException("Pairing field unavailable");
    }

    /** Consumes this exact field, clears the Editable before releasing bytes. */
    byte[] consume(){
        EditText current=field;field=null;
        byte[] result=null;
        try{
            if(current!=null)result=RelayEnrollmentPolicy.exactHex(current.getText(),size);
        }catch(RuntimeException unavailable){RelayEnrollmentPolicy.wipe(result);result=null;}
        finally{
            if(!clear(current)){RelayEnrollmentPolicy.wipe(result);result=null;}
        }
        return result;
    }

    void discard(){EditText current=field;field=null;clear(current);}

    private static boolean clear(EditText current){
        if(current==null)return true;
        boolean cleared=true;
        try{Editable e=current.getText();if(e!=null)e.clear();}catch(RuntimeException unavailable){cleared=false;}
        try{current.setText("");}catch(RuntimeException unavailable){cleared=false;}
        return cleared;
    }
}
