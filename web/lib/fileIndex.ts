import type { SampleFile } from "./types";

export type IndexedFile = SampleFile;

interface TrieNode {
  children: Map<string, TrieNode>;
  /** File name segments ending at this node. */
  files: IndexedFile[];
}

/**
 * Prefix index over path segments and file names for fast sidebar search.
 */
export class FilePrefixIndex {
  private root: TrieNode = { children: new Map(), files: [] };
  private allFiles: IndexedFile[];

  constructor(files: IndexedFile[]) {
    this.allFiles = [...files].sort((a, b) => a.path.localeCompare(b.path));
    for (const file of this.allFiles) {
      this.insertSegments(file.path, file);
      this.insertSegments(file.file_name, file);
    }
  }

  get size(): number {
    return this.allFiles.length;
  }

  list(limit = 200): IndexedFile[] {
    return this.allFiles.slice(0, limit);
  }

  search(query: string, limit = 200): IndexedFile[] {
    const q = query.trim().toLowerCase();
    if (!q) {
      return this.list(limit);
    }

    const fromTrie = this.collectFromTrie(q, limit * 2);
    const merged = new Map<number, IndexedFile>();
    for (const f of fromTrie) {
      merged.set(f.mft_index, f);
    }
    for (const f of this.allFiles) {
      if (merged.size >= limit) break;
      if (fileMatches(f, q)) {
        merged.set(f.mft_index, f);
      }
    }

    return [...merged.values()]
      .sort((a, b) => rank(a, q) - rank(b, q) || a.path.localeCompare(b.path))
      .slice(0, limit);
  }

  suggest(query: string, limit = 8): IndexedFile[] {
    return this.search(query, limit);
  }

  private insertSegments(text: string, file: IndexedFile) {
    const segments = text
      .split(/[\\/]/)
      .flatMap((seg) => [seg, ...seg.split(/(?=[A-Z._-])/)])
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);

    for (const segment of segments) {
      let node = this.root;
      for (const ch of segment) {
        let next = node.children.get(ch);
        if (!next) {
          next = { children: new Map(), files: [] };
          node.children.set(ch, next);
        }
        node = next;
        if (!node.files.includes(file)) {
          node.files.push(file);
        }
      }
    }
  }

  private collectFromTrie(prefix: string, limit: number): IndexedFile[] {
    let node = this.root;
    for (const ch of prefix) {
      const next = node.children.get(ch);
      if (!next) return [];
      node = next;
    }
    const out: IndexedFile[] = [];
    const seen = new Set<number>();
    const walk = (n: TrieNode) => {
      for (const f of n.files) {
        if (seen.has(f.mft_index)) continue;
        seen.add(f.mft_index);
        out.push(f);
        if (out.length >= limit) return;
      }
      for (const child of n.children.values()) {
        walk(child);
        if (out.length >= limit) return;
      }
    };
    walk(node);
    return out;
  }
}

function fileMatches(f: IndexedFile, q: string): boolean {
  const name = f.file_name.toLowerCase();
  const path = f.path.toLowerCase();
  return (
    name.startsWith(q) ||
    name.includes(q) ||
    path.includes(q) ||
    path.split(/[\\/]/).some((seg) => seg.startsWith(q) || seg.includes(q))
  );
}

function rank(f: IndexedFile, q: string): number {
  const name = f.file_name.toLowerCase();
  if (name.startsWith(q)) return 0;
  if (name.includes(q)) return 1;
  const path = f.path.toLowerCase();
  if (path.split(/[\\/]/).some((seg) => seg.startsWith(q))) return 2;
  if (path.includes(q)) return 3;
  return 4;
}
