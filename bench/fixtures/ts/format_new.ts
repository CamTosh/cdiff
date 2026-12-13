export function add(
  a: number,
  b: number,
): number {
  // this comment should be ignored
  return a + b;
}

export class Greeter {
  greet(
    name: string
  ): string {
    return `Hello, ${name}`;
  }
}
