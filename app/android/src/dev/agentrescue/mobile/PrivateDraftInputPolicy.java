package dev.agentrescue.mobile;

/** Byte-budget and accidental-credential guards for offline Git commit metadata only. */
final class PrivateDraftInputPolicy {
    private PrivateDraftInputPolicy(){}

    static int byteCap(String screen,String field){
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

    private static boolean wordChar(char c){
        return c=='_'||Character.isLetterOrDigit(c);
    }
}
