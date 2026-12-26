package dev.agentrescue.mobile;

/**
 * Ephemeral UI authority for one explicit, reviewed association between an
 * existing provider-verified private note anchor and a caller-reviewed Git
 * target. Rust must verify source evidence, project association, revision
 * and scope before admission and again on commit. This is neither a real Git
 * repository discovery mechanism nor an attestation of a live GitSync vault.
 * No provider IDs, URI grants, filesystem paths or note bodies are retained.
 */
final class VaultAssociationPolicy {
    interface Sink {
        /** Revalidate the complete typed Rust association before any local mutation. */
        boolean commit(String anchorCopyId,String associationRevision,String targetLabel);
    }
    private long session,request,ownerSession,lastRequest;
    private String targetLabel,associationRevision,anchorCopyId;

    boolean active(){return targetLabel!=null;}
    String targetLabel(){return targetLabel;}
    String associationRevision(){return associationRevision;}
    String anchorCopyId(){return anchorCopyId;}

    boolean begin(long session,long request,String targetLabel,String associationRevision){
        if(active()||session<=0||request<=lastRequest||!validLabel(targetLabel)
                ||!unsignedDecimal(associationRevision,true)||(ownerSession!=0&&ownerSession!=session))return false;
        ownerSession=session;lastRequest=request;
        this.session=session;this.request=request;this.targetLabel=targetLabel;
        this.associationRevision=associationRevision;
        return true;
    }

    /** Only a trusted Rust snapshot result, never user-entered verification flags. */
    boolean selectedAnchor(long session,long request,String anchorCopyId,
            boolean providerVerified,boolean projectLinked){
        if(!matches(session,request)||this.anchorCopyId!=null||!providerVerified||!projectLinked
                ||!unsignedDecimal(anchorCopyId,false))return false;
        this.anchorCopyId=anchorCopyId;
        return true;
    }

    boolean approve(long session,long request,String targetLabel,String anchorCopyId,
            String associationRevision,Sink sink){
        if(!matches(session,request)||this.anchorCopyId==null||!this.anchorCopyId.equals(anchorCopyId)
                ||!this.targetLabel.equals(targetLabel)||!this.associationRevision.equals(associationRevision)
                ||sink==null)return false;
        // Consume before returning to caller, including a failed commit.
        discard();
        try{return sink.commit(anchorCopyId,associationRevision,targetLabel);}
        catch(RuntimeException unavailable){return false;}
    }

    void discard(){session=0;request=0;targetLabel=null;associationRevision=null;anchorCopyId=null;}

    private boolean matches(long session,long request){
        return active()&&this.session==session&&this.request==request;
    }

    private static boolean unsignedDecimal(String value,boolean allowZero){
        if(value==null)return false;
        if(allowZero&&"0".equals(value))return true;
        if(!value.matches("[1-9][0-9]{0,19}"))return false;
        try{Long.parseUnsignedLong(value);return true;}
        catch(NumberFormatException invalid){return false;}
    }

    /** A display label only. Authoritative target validation remains in Rust. */
    private static boolean validLabel(String value){
        if(value==null||value.isEmpty()||value.length()>256)return false;
        int first=value.codePointAt(0),last=value.codePointBefore(value.length());
        if(Character.isWhitespace(first)||Character.isSpaceChar(first)
                ||Character.isWhitespace(last)||Character.isSpaceChar(last))return false;
        for(int i=0;i<value.length();){
            int c=value.codePointAt(i);
            int type=Character.getType(c);
            if(Character.isISOControl(c)||type==Character.FORMAT||type==Character.SURROGATE
                    ||type==Character.LINE_SEPARATOR||type==Character.PARAGRAPH_SEPARATOR)return false;
            i+=Character.charCount(c);
        }
        return true;
    }
}
