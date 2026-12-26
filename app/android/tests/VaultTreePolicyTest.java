package dev.agentrescue.mobile;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

public class VaultTreePolicyTest {
    private static final String DIR = "vnd.android.document/directory";
    private static int checked;
    private static VaultTreePolicy.Document doc(String id, String name, String mime) {
        return new VaultTreePolicy.Document(id, name, mime, false);
    }
    private static class Fake implements VaultTreePolicy.Provider {
        final Map<String,List<VaultTreePolicy.Document>> rows = new HashMap<>();
        byte[] body = "# Café\nNote".getBytes(StandardCharsets.UTF_8);
        int opens, cursors, closed, reads;
        String opened;
        boolean renameAfterRead, nullStream, zeroProgress;
        public VaultTreePolicy.Rows children(String parentId) throws IOException {
            final List<VaultTreePolicy.Document> values = rows.get(parentId);
            if (values == null) throw new IOException("No directory");
            final Iterator<VaultTreePolicy.Document> iterator = values.iterator();
            cursors++;
            return new VaultTreePolicy.Rows() {
                public VaultTreePolicy.Document next() { return iterator.hasNext() ? iterator.next() : null; }
                public void close() { closed++; }
            };
        }
        public InputStream openMarkdown(String id) {
            opens++;
            opened = id;
            if (nullStream) return null;
            return new ByteArrayInputStream(body) {
                @Override public synchronized int read(byte[] b, int off, int len) {
                    reads++;
                    return zeroProgress ? 0 : super.read(b,off,len);
                }
                @Override public void close() throws IOException {
                    super.close();
                    if (renameAfterRead) rows.put("folder:opaque", Arrays.asList(doc("new-id","Café.md","text/plain")));
                }
            };
        }
    }
    private static Fake nested() {
        Fake p = new Fake();
        p.rows.put("root:/opaque", Arrays.asList(doc("folder:opaque","Plans",DIR),doc("other","README.md","text/plain")));
        p.rows.put("folder:opaque", Arrays.asList(doc("file%id","Café.md","text/plain")));
        return p;
    }
    private static VaultTreePolicy.Result read(Fake p, String path) throws IOException {
        return VaultTreePolicy.read(p,"provider.example","root:/opaque",path);
    }
    private static void ok(boolean good) {
        if (!good) throw new AssertionError("case "+checked);
        checked++;
    }
    private static void refuse(Fake p, String path, boolean beforeOpen) throws IOException {
        try {
            read(p,path);
            throw new AssertionError("accepted case "+checked);
        } catch (IOException expected) {
            ok((!beforeOpen || p.opens==0) && p.cursors==p.closed);
        }
    }
    public static void main(String[] args) throws Exception {
        Fake p=nested();
        VaultTreePolicy.Result result=read(p,"Plans/Café.md");
        ok(result.path.equals("Plans/Café.md") && result.markdown.equals("# Café\nNote")
            && result.authority.equals("provider.example") && result.rootId.equals("root:/opaque")
            && result.documentId.equals("file%id") && p.opened.equals("file%id")
            && p.opens==1 && p.cursors==4 && p.closed==4);
        for(String bad : new String[]{"", "/Plans/Café.md", "../Café.md", "Plans//Café.md",
            "Plans/./Café.md", "Plans/.hidden.md", "Plans/ Café.md", "Plans/X.md ",
            "Plans\\Café.md", "content:Plans/Café.md", "Café.txt", "Café.MD", "Plans/\u202eCafé.md",
            "Plans/\u0000Café.md", "Plans/\ud800.md", "Plans/\u00a0Café.md", "界".repeat(86)+".md"}) {
            refuse(nested(),bad,true);
        }
        refuse(nested(),"plans/Café.md",true);
        refuse(nested(),"Plans/Other.md",true);
        refuse(nested(),"README.md/Child.md",true);
        refuse(nested(),"Plans.md",true);
        p=nested();p.rows.put("root:/opaque",Arrays.asList(doc("folder:opaque","Plans",DIR),doc("second","Plans",DIR)));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc("file%id","Café.md","text/plain"),doc("file%id","Different.md","text/plain")));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc("root:/opaque","Café.md","text/plain")));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(new VaultTreePolicy.Document("file%id","Café.md","text/plain",true)));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc("file%id","Café.md",DIR)));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc("file%id","Café.md","image/png")));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc(null,"Café.md","text/plain")));
        refuse(p,"Plans/Café.md",true);
        p=nested();p.body=new byte[65537];refuse(p,"Plans/Café.md",false);
        p=nested();p.body=new byte[]{(byte)0xc3};refuse(p,"Plans/Café.md",false);
        p=nested();p.body=new byte[0];refuse(p,"Plans/Café.md",false);
        p=nested();p.body=new byte[]{0};refuse(p,"Plans/Café.md",false);
        p=nested();p.body=" \r\n\t".getBytes(StandardCharsets.UTF_8);refuse(p,"Plans/Café.md",false);
        p=nested();p.nullStream=true;refuse(p,"Plans/Café.md",false);
        p=nested();p.zeroProgress=true;refuse(p,"Plans/Café.md",false);
        p=nested();p.renameAfterRead=true;refuse(p,"Plans/Café.md",false);
        p=nested();p.rows.put("folder:opaque",Arrays.asList(doc("file%id","Café.md","application/octet-stream")));
        ok(read(p,"Plans/Café.md").documentId.equals("file%id"));
        p=nested();p.body=new byte[65536];Arrays.fill(p.body,(byte)'a');
        ok(read(p,"Plans/Café.md").markdown.length()==65536);
        p=nested();List<VaultTreePolicy.Document> many=new ArrayList<>();
        many.add(doc("folder:opaque","Plans",DIR));
        for(int i=0;i<2048;i++) many.add(doc("item"+i,"other"+i,"text/plain"));
        p.rows.put("root:/opaque",many);refuse(p,"Plans/Café.md",true);
        // Budget is global, across the initial and post-read enumeration.
        p=nested();many=new ArrayList<>();many.add(doc("folder:opaque","Plans",DIR));
        for(int i=0;i<1022;i++) many.add(doc("item"+i,"other"+i,"text/plain"));
        p.rows.put("root:/opaque",many);ok(read(p,"Plans/Café.md").documentId.equals("file%id"));
        p=nested();many=new ArrayList<>();many.add(doc("folder:opaque","Plans",DIR));
        for(int i=0;i<1024;i++) many.add(doc("item"+i,"other"+i,"text/plain"));
        p.rows.put("root:/opaque",many);refuse(p,"Plans/Café.md",false);
        refuse(nested(),"a/".repeat(16)+"b.md",true);
        p=nested();
        try { VaultTreePolicy.read(p,"person@provider","root:/opaque","Plans/Café.md"); throw new AssertionError("accepted malformed authority"); }
        catch (IOException expected) { ok(p.cursors==0 && p.opens==0); }
        System.out.println("Vault tree policy: "+checked+" cases passed");
    }
}
