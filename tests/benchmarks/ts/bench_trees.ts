class Node { left: Node | null; right: Node | null; constructor(left: Node | null, right: Node | null) { this.left = left; this.right = right; } }

function grow(depth: number): Node {
    if (depth === 0) { return new Node(null, null); }
    return new Node(grow(depth - 1), grow(depth - 1));
}

function count(node: Node | null): number {
    if (node === null) { return 0; }
    return 1 + count(node.left) + count(node.right);
}

function work(): number {
    let total = 0;
    for (let i = 0; i < 120; i = i + 1) { total = total + count(grow(14)); }
    return total;
}

const start = performance.now();
const checksum = work();
const elapsed = performance.now() - start;
console.log(`trees checksum=${checksum} ms=${elapsed}`);
