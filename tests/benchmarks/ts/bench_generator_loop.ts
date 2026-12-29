function* upTo(end: number): Generator<number> {
    for (let i = 0; i < end; i = i + 1) { yield i; }
}

function work(): number {
    let total = 0;
    for (const value of upTo(10000000)) { total = total + value; }
    return total;
}

const start = performance.now();
const checksum = work();
const elapsed = performance.now() - start;
console.log(`generator_loop checksum=${checksum} ms=${elapsed}`);
