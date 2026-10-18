// Vite's "?url" imports (the file's address in the built page), for the type check outside mobile/'s Vite config.
declare module "*?url" {
  const url: string;
  export default url;
}
