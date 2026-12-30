// The little of Node the fixture uses. Orca's types carry no Node typings, and nothing is installed.
declare module 'node:fs' {
  export function readFileSync(path: URL): Uint8Array<ArrayBuffer>
}
