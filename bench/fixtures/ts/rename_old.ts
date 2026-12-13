export async function fetchUser(id: string): Promise<User> {
  const user = await db.users.find(id);
  return user;
}

export function login(email: string): Promise<Session> {
  return auth.login(email);
}
