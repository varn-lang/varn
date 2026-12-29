class Node { next: Node | null; value: number; constructor(next: Node | null, value: number) { this.next = next; this.value = value; } }

function byClass(node: Node, depth: number): number {
    if (depth === 0) { return node.value; }
    return byClass(node, depth - 1) + byClass(node, depth - 1);
}

function byNullable(node: Node | null, depth: number): number {
    if (depth === 0) { return node === null ? 0 : node.value; }
    return byNullable(node, depth - 1) + byNullable(node, depth - 1);
}

function byText(text: string, depth: number): number {
    if (depth === 0) { return text.length; }
    return byText(text, depth - 1) + byText(text, depth - 1);
}

function odd(node: Node, depth: number): number {
    if (depth === 0) { return node.value; }
    return even(node, depth - 1) + even(node, depth - 1);
}

function even(node: Node, depth: number): number {
    if (depth === 0) { return node.value; }
    return odd(node, depth - 1) + odd(node, depth - 1);
}

function work(): number {
    const node = new Node(null, 1);
    let total = 0;
    for (let i = 0; i < 10; i = i + 1) {
        total = total + byClass(node, 20) + byNullable(node, 20) + byText("abc", 20) + odd(node, 20);
    }
    return total;
}

const start = performance.now();
const checksum = work();
const elapsed = performance.now() - start;
console.log(`recursion_refs checksum=${checksum} ms=${elapsed}`);
