export function fetchUser(id: string): User {
  return db.find(id);
}
