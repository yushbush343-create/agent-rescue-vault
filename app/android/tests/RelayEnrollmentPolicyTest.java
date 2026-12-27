package dev.agentrescue.mobile;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Host policy only; Android picker/IME/device acceptance remains separate. */
public final class RelayEnrollmentPolicyTest {
    private static int count;
    private static void ok(boolean value){if(!value)throw new AssertionError("case "+count);count++;}
    private static boolean rejected(byte[] data) {
        try{RelayEnrollmentPolicy.readMetadata(new ByteArrayInputStream(data));return false;}
        catch(IOException expected){return true;}
    }
    private static String repeat(char value,int size){char[] a=new char[size];Arrays.fill(a,value);return new String(a);}
    public static void main(String[] args) throws Exception {
        RelayEnrollmentPolicy gate=new RelayEnrollmentPolicy();
        ok(!gate.busy());
        ok(!gate.pending());
        ok(gate.begin(0,1)==null);
        ok(gate.begin(9,0)==null);
        RelayEnrollmentPolicy.Ticket a=gate.begin(9,1);
        ok(a!=null&&gate.busy()&&a.request==1&&a.owner==9);
        ok(gate.pending());
        ok(gate.begin(9,2)==null);
        ok(gate.expectedPickerPause());
        ok(!gate.expectedPickerPause());
        ok(gate.claim(8,a.androidRequest)==null);
        ok(gate.claim(9,a.androidRequest+1)==null);
        ok(gate.claim(9,a.androidRequest)==a);
        ok(!gate.expectedPickerPause());
        ok(gate.claim(9,a.androidRequest)==null);
        ok(gate.complete(a,9));
        ok(!gate.complete(a,9)&&!gate.busy());
        ok(gate.begin(9,1)==null);
        RelayEnrollmentPolicy.Ticket b=gate.begin(9,2);
        ok(b.androidRequest>a.androidRequest);
        ok(gate.discard()&&gate.busy());
        ok(!gate.pending());
        ok(!gate.discard());
        ok(gate.claim(9,b.androidRequest)==b&&b.discarded());
        ok(!gate.complete(b,9)&&!gate.busy());
        RelayEnrollmentPolicy.Ticket c=gate.begin(9,3);
        ok(gate.claim(9,c.androidRequest)==c);
        ok(!gate.complete(c,10));
        RelayEnrollmentPolicy.Ticket d=gate.begin(9,4);
        int next=gate.nextRequest();
        ok(gate.destroy()==d&&!gate.busy());
        RelayEnrollmentPolicy recreated=new RelayEnrollmentPolicy();
        recreated.restoreNextRequest(next);
        RelayEnrollmentPolicy.Ticket fresh=recreated.begin(11,1);
        ok(fresh.androidRequest>d.androidRequest);
        ok(recreated.claim(11,d.androidRequest)==null);
        ok(recreated.claim(11,fresh.androidRequest)==fresh);
        ok(recreated.destroy()==null); // worker owns process slot
        ok(!recreated.complete(fresh,11));
        ok(RelayEnrollmentPolicy.isPickerRequest(fresh.androidRequest));
        ok(!RelayEnrollmentPolicy.isPickerRequest(12000));
        ok(!RelayEnrollmentPolicy.isPickerRequest(17309));
        RelayEnrollmentPolicy exhausted=new RelayEnrollmentPolicy();
        exhausted.restoreNextRequest(11999);
        RelayEnrollmentPolicy.Ticket last=exhausted.begin(12,1);
        ok(last!=null&&last.androidRequest==11999);
        ok(exhausted.claim(12,11999)==last);
        ok(exhausted.complete(last,12));
        ok(exhausted.begin(12,2)==null);
        ok(exhausted.mountField(12,2,64)!=null);

        RelayEnrollmentPolicy fields=new RelayEnrollmentPolicy();
        ok(fields.mountField(0,1,32)==null);
        ok(fields.mountField(8,1,33)==null);
        RelayEnrollmentPolicy.FieldTicket fingerprint=fields.mountField(8,1,64);
        ok(fingerprint!=null&&fingerprint.size==64);
        ok(fields.mountField(8,2,32)==null);
        ok(fields.begin(8,2)==null);
        ok(!fields.consumeField(fingerprint,9));
        ok(fields.consumeField(fingerprint,8));
        ok(!fields.consumeField(fingerprint,8));
        ok(fields.mountField(8,1,64)==null);
        RelayEnrollmentPolicy.FieldTicket oneTime=fields.mountField(8,2,32);
        ok(oneTime!=null);
        fields.discardField();
        ok(!fields.consumeField(oneTime,8));
        ok(fields.mountField(8,2,32)==null);
        RelayEnrollmentPolicy.FieldTicket newField=fields.mountField(8,3,32);
        ok(newField!=null);
        fields.destroy();
        ok(!fields.consumeField(newField,8));
        byte[] metadata="{\"version\":1}".getBytes(StandardCharsets.UTF_8);
        ok(Arrays.equals(metadata,RelayEnrollmentPolicy.readMetadata(new ByteArrayInputStream(metadata))));
        ok(rejected(new byte[0]));
        ok(rejected("[]".getBytes(StandardCharsets.UTF_8)));
        ok(rejected(new byte[]{'{',(byte)0xff,'}'}));
        ok(rejected(new byte[]{'{',0,'}'}));
        ok(rejected(new byte[RelayEnrollmentPolicy.MAX_METADATA_BYTES+1]));
        byte[] max=new byte[RelayEnrollmentPolicy.MAX_METADATA_BYTES];
        Arrays.fill(max,(byte)' ');max[0]='{';max[max.length-1]='}';
        ok(RelayEnrollmentPolicy.readMetadata(new ByteArrayInputStream(max)).length==max.length);
        try{RelayEnrollmentPolicy.readMetadata(new InputStream(){public int read(){return 0;}public int read(byte[] x,int off,int len){return 0;}});ok(false);}
        catch(IOException expected){ok(true);}
        byte[] fp=RelayEnrollmentPolicy.exactHex(repeat('a',64),64);
        ok(fp!=null&&fp.length==64&&fp[0]=='a');
        ok(RelayEnrollmentPolicy.exactHex(repeat('A',64),64)==null);
        ok(RelayEnrollmentPolicy.exactHex(repeat('0',64),64)==null);
        ok(RelayEnrollmentPolicy.exactHex(repeat('a',63),64)==null);
        ok(RelayEnrollmentPolicy.exactHex(repeat('a',65),64)==null);
        byte[] code=RelayEnrollmentPolicy.exactHex(repeat('f',32),32);
        ok(code!=null&&code.length==32&&code[31]=='f');
        ok(RelayEnrollmentPolicy.exactHex(repeat('f',31)+" ",32)==null);
        ok(RelayEnrollmentPolicy.exactHex(repeat('f',31)+"\u200b",32)==null);
        ok(RelayEnrollmentPolicy.exactHex(repeat('0',32),32)==null);
        ok(RelayEnrollmentPolicy.exactHex("123",3)==null);
        CharSequence noString=new CharSequence(){
            public int length(){return 32;}
            public char charAt(int i){return 'b';}
            public CharSequence subSequence(int a,int b){throw new AssertionError("No copied substring");}
            public String toString(){throw new AssertionError("No String conversion");}
        };
        byte[] direct=RelayEnrollmentPolicy.exactHex(noString,32);
        ok(direct!=null&&direct[0]=='b');
        RelayEnrollmentPolicy.wipe(direct);
        ok(direct[31]==0);
        RelayEnrollmentPolicy.wipe(fp);RelayEnrollmentPolicy.wipe(code);
        ok(fp[0]==0&&fp[63]==0&&code[0]==0&&code[31]==0);
        System.out.println("Relay enrollment policy: "+count+" cases passed");
    }
}
