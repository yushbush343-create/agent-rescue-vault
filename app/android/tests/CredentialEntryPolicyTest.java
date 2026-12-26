package dev.agentrescue.mobile;

import java.util.Arrays;

public final class CredentialEntryPolicyTest {
    private static int checked;
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    private static boolean zero(byte[] value){
        for(byte b:value)if(b!=0)return false;
        return true;
    }
    private static CharSequence synthetic(){
        // Deliberately fake input, no production token pattern or secret.
        return new StringBuilder("dummy-test-only-123");
    }
    public static void main(String[] args){
        CredentialEntryPolicy gate=new CredentialEntryPolicy();
        ok(!gate.active());
        ok(!gate.begin(0,1,"repo-scope"));
        ok(!gate.begin(1,0,"repo-scope"));
        ok(!gate.begin(1,1,"bad\nlabel"));
        ok(gate.begin(1,1,"repo-scope"));
        ok(!gate.begin(1,2,"other"));
        final byte[][] observed=new byte[1][];
        ok(!gate.submit(2,1,"repo-scope",synthetic(),bytes->{throw new AssertionError();}));
        ok(!gate.submit(1,2,"repo-scope",synthetic(),bytes->{throw new AssertionError();}));
        ok(!gate.submit(1,1,"other",synthetic(),bytes->{throw new AssertionError();}));
        ok(gate.active());
        ok(gate.submit(1,1,"repo-scope",synthetic(),bytes->{
            observed[0]=bytes;
            return Arrays.equals(bytes,new byte[]{100,117,109,109,121,45,116,101,115,116,45,111,110,108,121,45,49,50,51});
        }));
        ok(zero(observed[0])&&!gate.active());
        ok(!gate.submit(1,1,"repo-scope",synthetic(),bytes->{throw new AssertionError();}));
        ok(!gate.begin(1,1,"repo-scope"));
        ok(!gate.begin(2,2,"repo-scope"));
        long next=2;
        for(CharSequence invalid:new CharSequence[]{null,""," leading","trailing ","line\n", "tab\t", "\u0000","é","\ud800","a".repeat(513)}){
            long token=next++;
            ok(gate.begin(1,token,"scope"));
            ok(!gate.submit(1,token,"scope",invalid,bytes->{throw new AssertionError();})&&!gate.active());
        }
        long rejected=next++;
        ok(gate.begin(1,rejected,"scope"));
        ok(!gate.submit(1,rejected,"scope",synthetic(),bytes->{observed[0]=bytes;return false;})&&zero(observed[0]));
        long failed=next++;
        ok(gate.begin(1,failed,"scope"));
        ok(!gate.submit(1,failed,"scope",synthetic(),bytes->{observed[0]=bytes;throw new IllegalStateException("synthetic");})&&zero(observed[0]));
        long discarded=next++;
        ok(gate.begin(1,discarded,"scope"));
        gate.discard();
        ok(!gate.active()&&!gate.submit(1,discarded,"scope",synthetic(),bytes->{throw new AssertionError();}));
        ok(!gate.begin(1,discarded,"scope"));
        long fresh=next++;
        ok(gate.begin(1,fresh,"scope"));
        ok(!gate.submit(1,discarded,"scope",synthetic(),bytes->{throw new AssertionError();})&&gate.active());
        ok(gate.submit(1,fresh,"scope","a".repeat(512),bytes->{observed[0]=bytes;return bytes.length==512;})&&zero(observed[0]));
        // The sink must not rely on String conversion from editable input.
        CharSequence mutable=new CharSequence(){
            public int length(){return 3;}
            public char charAt(int i){return "abc".charAt(i);}
            public CharSequence subSequence(int s,int e){throw new AssertionError();}
            public String toString(){throw new AssertionError();}
        };
        long mutableToken=next++;
        ok(gate.begin(1,mutableToken,"scope"));
        ok(gate.submit(1,mutableToken,"scope",mutable,bytes->{observed[0]=bytes;return bytes.length==3;})&&zero(observed[0]));
        System.out.println("Credential entry policy: "+checked+" cases passed");
    }
}
