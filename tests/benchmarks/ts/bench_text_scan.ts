function work(): number {
    const text = "the quick brown fox jumps over the lazy dog 0123456789";
    let total = 0;
    for (let k = 0; k < 1000000; k = k + 1) {
        for (let i = 0; i < text.length; i = i + 1) { total = (total + text.charCodeAt(i)) & 1048575; }
    }
    return total;
}

const start = performance.now();
const checksum = work();
const elapsed = performance.now() - start;
console.log(`text_scan checksum=${checksum} ms=${elapsed}`);
