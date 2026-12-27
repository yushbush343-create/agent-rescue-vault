package dev.agentrescue.mobile;

/** Byte-budget and accidental-credential guards for explicit private metadata only. */
final class PrivateDraftInputPolicy {
    private PrivateDraftInputPolicy(){}

    static int byteCap(String screen,String field){
        if(LayoutPolicy.providerProfileLabelInput(screen))
            return "Profile label".equals(field)?64:0;
        if(LayoutPolicy.providerProfileInput(screen))
            return "Agent display name".equals(field)?128:0;
        if(!LayoutPolicy.privateDraftInput(screen)||field==null)return 0;
        switch(field){
            case "Author name":return 128;
            case "Author email":return 254;
            case "Commit Unix seconds":return 12;
            case "Commit timezone (+HHMM or -HHMM)":return 5;
            case "Commit message":return 512;
            default:return 0;
        }
    }

    /**
     * Check the exact UTF-8 size of the prospective edit without creating a
     * rewritten String or truncating an accepted value. Reject malformed
     * UTF-16, including split surrogate pairs. Empty edits are valid while
     * typing; authoritative format/content validation remains in Rust.
     */
    static boolean fitsReplacement(CharSequence destination,int dstart,int dend,
            CharSequence source,int start,int end,int cap){
        if(destination==null||source==null||cap<=0||dstart<0||dend<dstart||dend>destination.length()
                ||start<0||end<start||end>source.length())return false;
        int inserted=end-start;
        long units=(long)destination.length()-(dend-dstart)+inserted;
        if(units>cap)return false;
        int bytes=0;
        for(int i=0;i<units;i++){
            char c=editedChar(destination,dstart,dend,source,start,inserted,i);
            if(Character.isHighSurrogate(c)){
                if(++i>=units||!Character.isLowSurrogate(
                        editedChar(destination,dstart,dend,source,start,inserted,i)))return false;
                bytes+=4;
            }else if(Character.isLowSurrogate(c))return false;
            else if(c<0x80)bytes++;
            else if(c<0x800)bytes+=2;
            else bytes+=3;
            if(bytes>cap)return false;
        }
        return true;
    }

    private static char editedChar(CharSequence destination,int dstart,int dend,
            CharSequence source,int start,int inserted,int index){
        if(index<dstart)return destination.charAt(index);
        int after=index-dstart;
        if(after<inserted)return source.charAt(start+after);
        return destination.charAt(dend+after-inserted);
    }

    /** Conservative known-token metadata paste guard, not a general secret scanner. */
    static boolean looksCredentialLikeMetadata(CharSequence value){
        if(CredentialWorkerPolicy.looksCredentialLikeTarget(value))return true;
        if(value==null)return false;
        for(int i=0;i<value.length();i++){
            if(i>0&&wordChar(value.charAt(i-1)))continue;
            for(String prefix:new String[]{"sk-","xoxb-","xoxp-"}){
                if(value.length()-i<prefix.length())continue;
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

    /**
     * Provider labels are nonsecret profile metadata, never credential input.
     * Reject likely pasted tokens without constructing a String. The Gemini
     * prefix check requires a substantial token-like suffix, so an ordinary
     * name such as Aiza is not rejected.
     */
    static boolean looksCredentialLikeProviderName(CharSequence value){
        if(looksCredentialLikeMetadata(value))return true;
        if(value==null)return false;
        for(int i=0;i<value.length();i++){
            if(i>0&&wordChar(value.charAt(i-1)))continue;
            if(prefixAt(value,i,"AIza")&&tokenSuffix(value,i+4)>=20)return true;
            for(String prefix:new String[]{"bearer ","api_key=","api-key=","api key:","api key ","api token ","token "})
                if(prefixAt(value,i,prefix)&&tokenSuffix(value,i+prefix.length())>=8)return true;
        }
        return false;
    }
    private static boolean prefixAt(CharSequence value,int start,String prefix){
        if(value.length()-start<prefix.length())return false;
        for(int i=0;i<prefix.length();i++)
            if(Character.toLowerCase(value.charAt(start+i))!=Character.toLowerCase(prefix.charAt(i)))return false;
        return true;
    }
    private static int tokenSuffix(CharSequence value,int start){
        int i=start;
        while(i<value.length()&&value.charAt(i)==' ')i++;
        int first=i;
        while(i<value.length()){
            char c=value.charAt(i);
            if(!((c>='a'&&c<='z')||(c>='A'&&c<='Z')||(c>='0'&&c<='9')||c=='_'||c=='-'||c=='.'))break;
            i++;
        }
        return i-first;
    }
    private static CharSequence prospectiveEdit(CharSequence destination,int dstart,int dend,
            CharSequence source,int start,int end){
        final int inserted=end-start;
        final int units=destination.length()-(dend-dstart)+inserted;
        // Read the prospective edit, never copy it to an immutable String.
        return new CharSequence(){
            @Override public int length(){return units;}
            @Override public char charAt(int index){
                return editedChar(destination,dstart,dend,source,start,inserted,index);
            }
            @Override public CharSequence subSequence(int first,int last){throw new UnsupportedOperationException();}
        };
    }
    static boolean fitsProviderNameReplacement(CharSequence destination,int dstart,int dend,
            CharSequence source,int start,int end,int cap){
        if(!fitsReplacement(destination,dstart,dend,source,start,end,cap))return false;
        return !looksCredentialLikeProviderName(prospectiveEdit(destination,dstart,dend,source,start,end));
    }

    /** Mirror the catalog's conservative token/long-segment guard before JNI. */
    static boolean looksCredentialLikeProviderProfileLabel(CharSequence value){
        if(looksCredentialLikeProviderName(value))return true;
        if(value==null)return false;
        int segment=0;
        for(int i=0;i<value.length();i++){
            if(i==0||value.charAt(i-1)==' '){
                for(String prefix:new String[]{"sk-","sk_","ghp_","gho_","github_pat_","glpat-",
                        "xoxb-","xoxp-","aiza","eyj","bearer","api_key","apikey","token-","secret-"})
                    if(prefixAt(value,i,prefix))return true;
            }
            char c=value.charAt(i);
            if(c==' '||c=='-'||c=='_')segment=0;
            else if(++segment>24)return true;
        }
        return false;
    }

    /** Profile labels are bounded ASCII descriptive labels; format remains Rust's authority. */
    static boolean fitsProviderProfileLabelReplacement(CharSequence destination,int dstart,int dend,
            CharSequence source,int start,int end,int cap){
        if(!fitsReplacement(destination,dstart,dend,source,start,end,cap))return false;
        CharSequence proposed=prospectiveEdit(destination,dstart,dend,source,start,end);
        if(looksCredentialLikeProviderProfileLabel(proposed))return false;
        for(int i=0;i<proposed.length();i++){
            char c=proposed.charAt(i);
            if(!((c>='A'&&c<='Z')||(c>='a'&&c<='z')||(c>='0'&&c<='9')||c==' '||c=='-'||c=='_'))return false;
        }
        return true;
    }

    private static boolean wordChar(char c){
        return c=='_'||Character.isLetterOrDigit(c);
    }
}
