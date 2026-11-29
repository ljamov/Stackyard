/**
 * Files that usually hold passwords or keys. They are not refused, since a
 * site may need some of them on its server, but uploading one is confirmed
 * first, and pushing on save never sends them.
 */
const SECRET_NAMES = [
  /^\.env(\..+)?$/i,
  /\.(pem|key|p12|pfx|kdbx|ppk)$/i,
  /^id_(rsa|dsa|ecdsa|ed25519)(\.pub)?$/i,
  /^\.htpasswd$/i,
  /^\.(npmrc|pypirc|netrc|pgpass|my\.cnf)$/i,
  /^(credentials|secrets?|service-account)(\..+)?\.json$/i,
  /^auth\.json$/i,
  /\.(sql|sql\.gz|sql\.zip)$/i,
];

/** True for a file that usually holds passwords, keys or a database dump. */
export function looksSecret(path: string): boolean {
  const name = path.slice(path.lastIndexOf("/") + 1);
  return SECRET_NAMES.some((re) => re.test(name));
}

/** The files of `paths` that look secret. */
export function secretsIn(paths: string[]): string[] {
  return paths.filter(looksSecret);
}
