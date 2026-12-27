package dev.agentrescue.mobile;

import android.content.Context;
import android.os.Build;
import android.os.Parcelable;
import android.util.SparseArray;
import android.view.View;
import android.view.ViewStructure;
import android.widget.LinearLayout;

/**
 * A mounted root can only become more private, never downgrade. Separate
 * from accessibility: TalkBack retains ordinary view semantics.
 */
final class SecureScreenRoot extends LinearLayout {
    private boolean protectedContent;
    SecureScreenRoot(Context context){super(context);setOrientation(VERTICAL);}
    boolean isProtected(){return protectedContent;}
    void protect(){
        protectedContent=true;
        setSaveEnabled(false);
        setSaveFromParentEnabled(false);
        setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        if(Build.VERSION.SDK_INT>=29)
            setImportantForContentCapture(View.IMPORTANT_FOR_CONTENT_CAPTURE_NO_EXCLUDE_DESCENDANTS);
    }
    @Override public void dispatchProvideStructure(ViewStructure structure){
        if(protectedContent){structure.setChildCount(0);return;}
        super.dispatchProvideStructure(structure);
    }
    @Override public void dispatchProvideAutofillStructure(ViewStructure structure,int flags){
        // Even a request explicitly including unimportant views may not
        // traverse the credential or private Markdown hierarchy.
        if(protectedContent){structure.setAutofillId(getAutofillId());structure.setChildCount(0);return;}
        super.dispatchProvideAutofillStructure(structure,flags);
    }
    @Override protected void dispatchSaveInstanceState(SparseArray<Parcelable> container){
        if(!protectedContent)super.dispatchSaveInstanceState(container);
    }
    @Override protected void dispatchRestoreInstanceState(SparseArray<Parcelable> container){
        if(!protectedContent)super.dispatchRestoreInstanceState(container);
    }
}
