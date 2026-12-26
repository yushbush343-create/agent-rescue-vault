package dev.agentrescue.mobile;

import android.os.Build;
import android.text.Editable;
import android.text.InputType;
import android.text.method.PasswordTransformationMethod;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;

/** Thin platform helper, intentionally not wired to an Activity or native request in this wave. */
final class SecureCredentialFields {
    private final CredentialWorkerPolicy.Review review;
    private EditText username,token;
    private SecureCredentialFields(CredentialWorkerPolicy.Review review,EditText username,EditText token){
        this.review=review;this.username=username;this.token=token;
    }

    /** Configure dedicated, freshly mounted fields after exact scope review. */
    static SecureCredentialFields configure(Window window,CredentialWorkerPolicy.Review review,
            EditText username,EditText token){
        if(window==null||review==null||username==null||token==null||username==token)
            throw new IllegalArgumentException("Invalid credential entry fields");
        // The caller is responsible for retaining this flag until a non-private
        // replacement frame has drawn; this helper never clears the flag.
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        configureOne(username,false);
        configureOne(token,true);
        return new SecureCredentialFields(review,username,token);
    }

    private static void configureOne(EditText field,boolean masked){
        field.setSingleLine(true);
        field.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                |(masked?InputType.TYPE_TEXT_VARIATION_PASSWORD:InputType.TYPE_TEXT_VARIATION_NORMAL));
        if(masked)field.setTransformationMethod(PasswordTransformationMethod.getInstance());
        field.setImeOptions(EditorInfo.IME_ACTION_DONE|EditorInfo.IME_FLAG_FORCE_ASCII
                |EditorInfo.IME_FLAG_NO_EXTRACT_UI|EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        field.setFreezesText(false);
        field.setSaveEnabled(false);
        field.setSaveFromParentEnabled(false);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        if(Build.VERSION.SDK_INT>=29)
            field.setImportantForContentCapture(View.IMPORTANT_FOR_CONTENT_CAPTURE_NO);
        if(!clearOne(field))throw new IllegalStateException("Credential input unavailable");
    }

    /**
     * Dedicated explicit submit only. No editable.toString, generic action
     * payload, or credential rendering. Caller schedules returned Task
     * immediately or discards on failure; no I/O is performed by this helper.
     */
    CredentialWorkerPolicy.Task submit(CredentialWorkerPolicy gate){
        // Consume these exact mounted fields; a stale view cannot reference
        // or clear the fields of a newer review.
        EditText userField=username,tokenField=token;
        username=null;token=null;
        CredentialWorkerPolicy.Task task=null;
        try{
            if(gate!=null&&userField!=null&&tokenField!=null)
                task=gate.submit(review,userField.getText(),tokenField.getText());
        }catch(RuntimeException unavailable){
            if(gate!=null)gate.discard(review);
        }finally{
            boolean cleared=clearOne(userField)&clearOne(tokenField);
            if(!cleared){
                if(gate!=null)gate.discard(review);
                task=null;
            }
        }
        return task;
    }

    /** Call on navigation, cancel, submission failure, pause, rotation and destruction. */
    void discard(CredentialWorkerPolicy gate){
        EditText userField=username,tokenField=token;
        username=null;token=null;
        try{if(gate!=null)gate.discard(review);}
        finally{clearOne(userField);clearOne(tokenField);}
    }

    /**
     * Remove logical editable contents and drop view references after use.
     * This cannot prove erasure of keyboard, JVM or framework internal copies.
     */
    private static boolean clearOne(EditText field){
        if(field==null)return true;
        boolean cleared=true;
        try{
            Editable current=field.getText();
            if(current!=null)current.clear();
        }catch(RuntimeException unavailable){cleared=false;}
        try{field.setText("");}
        catch(RuntimeException unavailable){cleared=false;}
        return cleared;
    }
}
