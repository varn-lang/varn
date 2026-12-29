class Point { x: number; y: number; constructor(x: number, y: number) { this.x = x; this.y = y; } }

function work(): number {
    const ring: Point[] = [];
    for (let i = 0; i < 64; i = i + 1) { ring.push(new Point(i, i)); }
    for (let i = 0; i < 20000000; i = i + 1) { ring[i & 63] = new Point(i, 2); }
    let total = 0;
    for (let i = 0; i < 64; i = i + 1) { total = total + ring[i].x; }
    return total;
}

const start = performance.now();
const checksum = work();
const elapsed = performance.now() - start;
console.log(`short_objects checksum=${checksum} ms=${elapsed}`);
