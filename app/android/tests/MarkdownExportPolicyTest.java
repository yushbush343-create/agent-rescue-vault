package dev.agentrescue.mobile;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

public class MarkdownExportPolicyTest {
    private static int checked;
    private static void ok(boolean good){if(!good)throw new AssertionError("case "+checked);checked++;}
    private static void reject(String text,int cap){
        try {MarkdownExportPolicy.exactBytes(text,cap);throw new AssertionError("accepted case "+checked);}
        catch(IOException expected){checked++;}
    }
    public static void main(String[] args) throws Exception {
        ok(MarkdownExportPolicy.byteCap("agent-rescue-history.md")==8192);
        ok(MarkdownExportPolicy.byteCap("note-1.md")==65536);
        ok(MarkdownExportPolicy.byteCap("note-18446744073709551615.md")==65536);
        for(String invalid:new String[]{null,"note-0.md","note-01.md","note-18446744073709551616.md",
                "note-999999999999999999999.md","../note-1.md","note-1.md\n","note-1.MD","Plans/secret.md",
                "note-+1.md","note-1.md/other","note-١.md","agent-rescue-history.md.backup"})
            ok(MarkdownExportPolicy.byteCap(invalid)==0);
        String unicode="\ufeff# Café 😀\r\nTrailing  \n";
        ok(Arrays.equals(MarkdownExportPolicy.exactBytes(unicode,65536),unicode.getBytes(StandardCharsets.UTF_8)));
        ok(MarkdownExportPolicy.exactBytes("a".repeat(8192),8192).length==8192);
        ok(MarkdownExportPolicy.exactBytes("a".repeat(65536),65536).length==65536);
        reject("a".repeat(8193),8192);reject("a".repeat(65537),65536);
        reject("界".repeat(21846),65536);reject(null,8192);reject("",8192);reject("\ud800",65536);
        MarkdownExportPolicy gate=new MarkdownExportPolicy();
        ok(gate.begin(0,"note-1.md")==null);
        MarkdownExportPolicy.Ticket a=gate.begin(10,"note-1.md");
        ok(a!=null&&a.owner==10&&a.cap==65536&&gate.busy());
        ok(gate.begin(10,"note-2.md")==null);
        ok(gate.claimPicker(11,a.request)==null);
        ok(gate.claimPicker(10,a.request+1)==null);
        ok(gate.claimPicker(10,a.request)==a);
        ok(gate.claimPicker(10,a.request)==null);
        ok(gate.complete(a,10)&&!gate.busy());
        MarkdownExportPolicy.Ticket b=gate.begin(10,"agent-rescue-history.md");
        ok(b.cap==8192&&b.request!=a.request);
        ok(gate.claimPicker(10,a.request)==null&&gate.busy());
        ok(!gate.complete(a,10)&&gate.busy());
        int next=gate.nextRequest();
        gate.destroy();
        MarkdownExportPolicy recreated=new MarkdownExportPolicy();
        recreated.restoreNextRequest(next);
        MarkdownExportPolicy.Ticket c=recreated.begin(20,"note-2.md");
        ok(c.request>b.request&&recreated.claimPicker(20,b.request)==null);
        ok(recreated.claimPicker(20,c.request)==c&&!recreated.complete(c,21));
        recreated.restoreNextRequest(17306);
        MarkdownExportPolicy.Ticket last=recreated.begin(20,"note-3.md");
        ok(last.request==17306&&recreated.complete(last,20));
        ok(recreated.begin(20,"note-4.md")==null);
        ok(MarkdownExportPolicy.isExportRequest(a.request)&&MarkdownExportPolicy.isExportRequest(17306)
                &&!MarkdownExportPolicy.isExportRequest(17307)&&!MarkdownExportPolicy.isExportRequest(17309));
        ok(!MarkdownExportPolicy.writeBusy());
        ok(MarkdownExportPolicy.reserveWrite(a)&&MarkdownExportPolicy.writeBusy());
        ok(!MarkdownExportPolicy.reserveWrite(b)&&!MarkdownExportPolicy.releaseWrite(b));
        ok(MarkdownExportPolicy.releaseWrite(a)&&!MarkdownExportPolicy.writeBusy());
        ok(MarkdownExportPolicy.reserveWrite(c)&&!MarkdownExportPolicy.releaseWrite(a));
        ok(MarkdownExportPolicy.releaseWrite(c)&&!MarkdownExportPolicy.writeBusy());
        System.out.println("Markdown export policy: "+checked+" cases passed");
    }
}
