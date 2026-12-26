package dev.agentrescue.mobile;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Read one explicitly requested note relative to an already selected SAF tree.
 * The provider supplies opaque IDs and direct child rows, never filesystem paths.
 * No URI persistence, filesystem access or writes. The identity evidence is
 * provider-relative and ephemeral; it is not proof of Git/Obsidian registration.
 */
final class VaultTreePolicy {
    static final int MAX_DEPTH = 16;
    static final int MAX_ROWS = 2048;
    static final int MAX_BYTES = 64 * 1024;
    private static final int MAX_ID = 4096;
    private static final String DIRECTORY = "vnd.android.document/directory";

    interface Rows extends AutoCloseable {
        /** One direct child, or null only at exhaustion. */
        Document next() throws IOException;
        @Override void close() throws IOException;
    }

    interface Provider {
        Rows children(String parentId) throws IOException;
        InputStream openMarkdown(String documentId) throws IOException;
    }

    static final class Document {
        final String id, name, mime;
        final boolean virtual;
        Document(String id, String name, String mime, boolean virtual) {
            this.id = id;
            this.name = name;
            this.mime = mime;
            this.virtual = virtual;
        }
    }

    static final class Result {
        final String authority, rootId, path, documentId, markdown;
        private Result(String authority, String rootId, String path, String documentId, String markdown) {
            this.authority = authority;
            this.rootId = rootId;
            this.path = path;
            this.documentId = documentId;
            this.markdown = markdown;
        }
    }

    private static IOException invalid() {
        // Provider IDs, names, and note content must not appear in error logs.
        return new IOException("Note unavailable, ambiguous, changed or exceeds vault read limits");
    }

    private static boolean whitespace(int c) {
        return Character.isSpaceChar(c) || (c >= 9 && c <= 13) || c == 0x85;
    }

    /** Mirror the core relative Markdown label constraints before any provider access. */
    private static String[] segments(String path) throws IOException {
        if (path == null || path.length() > 256 || path.getBytes(StandardCharsets.UTF_8).length > 256
                || !path.endsWith(".md")) throw invalid();
        String[] parts = path.split("/", -1);
        if (parts.length > MAX_DEPTH) throw invalid();
        for (String part : parts) {
            if (part.isEmpty() || part.startsWith(".") || whitespace(part.codePointAt(0))
                    || whitespace(part.codePointBefore(part.length()))) throw invalid();
            for (int i = 0; i < part.length();) {
                int c = part.codePointAt(i);
                if (Character.isISOControl(c) || (c >= 0xd800 && c <= 0xdfff)
                        || "\\:[]|#?*<>\"".indexOf(c) >= 0
                        || c == 0x061c || c == 0x200e || c == 0x200f
                        || (c >= 0x202a && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069))
                    throw invalid();
                i += Character.charCount(c);
            }
        }
        return parts;
    }

    static void validateRelativePath(String path) throws IOException {
        segments(path);
    }

    private static boolean validId(String id) {
        // IDs are opaque; do not parse separators, percent escapes or colons.
        return id != null && !id.isEmpty() && id.length() <= MAX_ID;
    }

    private static final class Budget {
        int rows;
        void consume() throws IOException {
            if (++rows > MAX_ROWS) throw invalid();
        }
    }

    private static List<String> resolve(Provider provider, String rootId, String[] parts, Budget budget)
            throws IOException {
        List<String> chain = new ArrayList<>();
        chain.add(rootId);
        for (int i = 0; i < parts.length; i++) {
            Document match = null;
            Set<String> ids = new HashSet<>();
            try (Rows rows = provider.children(chain.get(chain.size()-1))) {
                if (rows == null) throw invalid();
                for (Document row; (row = rows.next()) != null;) {
                    budget.consume();
                    if (!validId(row.id) || row.name == null || row.mime == null
                            || !ids.add(row.id)) throw invalid();
                    if (parts[i].equals(row.name)) {
                        if (match != null) throw invalid();
                        match = row;
                    }
                }
            }
            if (match == null || match.virtual || chain.contains(match.id)) throw invalid();
            boolean last = i == parts.length-1;
            if (!last && !DIRECTORY.equals(match.mime)) throw invalid();
            // Some legitimate providers assign .md files text/plain or generic binary.
            if (last && !(match.mime.startsWith("text/") || "application/markdown".equals(match.mime)
                    || "application/octet-stream".equals(match.mime))) throw invalid();
            chain.add(match.id);
        }
        return chain;
    }

    private static String readBody(Provider provider, String documentId) throws IOException {
        try (InputStream stream = provider.openMarkdown(documentId)) {
            if (stream == null) throw invalid();
            ByteArrayOutputStream buffer = new ByteArrayOutputStream();
            byte[] chunk = new byte[4096];
            for (;;) {
                // Request at most a one-byte sentinel beyond the allowed payload.
                int limit = Math.min(chunk.length, MAX_BYTES - buffer.size() + 1);
                int count = stream.read(chunk, 0, limit);
                if (count == -1) break;
                if (count <= 0 || count > limit || count > MAX_BYTES - buffer.size()) throw invalid();
                buffer.write(chunk, 0, count);
            }
            if (buffer.size() == 0) throw invalid();
            String body = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(buffer.toByteArray())).toString();
            boolean nonBlank = false;
            for (int i = 0; i < body.length();) {
                int c = body.codePointAt(i);
                if (Character.isISOControl(c) && c != '\r' && c != '\n' && c != '\t') throw invalid();
                if (c != 0xfeff && !whitespace(c)) nonBlank = true;
                i += Character.charCount(c);
            }
            if (!nonBlank) throw invalid();
            return body;
        }
    }

    /** Call off the UI thread; a stalled provider can still block an individual operation. */
    static Result read(Provider provider, String authority, String rootId, String relativePath)
            throws IOException {
        String[] parts = segments(relativePath);
        if (provider == null || authority == null || !authority.matches("[A-Za-z0-9_.-]{1,255}")
                || !validId(rootId)) throw invalid();
        Budget budget = new Budget();
        try {
            List<String> chain = resolve(provider, rootId, parts, budget);
            String documentId = chain.get(chain.size()-1);
            String body = readBody(provider, documentId);
            // Catch ordinary renames and substitutions during reading. Providers
            // are authoritative for their own IDs, so this is not an atomic snapshot.
            if (!chain.equals(resolve(provider, rootId, parts, budget))) throw invalid();
            return new Result(authority, rootId, relativePath, documentId, body);
        } catch (IOException | RuntimeException unavailable) {
            throw invalid();
        }
    }

    private VaultTreePolicy() {}
}
