package dev.agentrescue.mobile;

import android.os.Build;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.Spanned;
import android.text.method.PasswordTransformationMethod;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;

/** A dedicated masked, ephemeral field. No String conversion or generic action. */
final class SecurePairingField {
    private EditText field;
    private final int size;
    SecurePairingField(Window window,EditText field,int size){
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
