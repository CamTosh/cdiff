export async function getUser(id: string): Promise<User> {
  const user = await db.users.find(id);
  return user;
}

export function login(email: string, remember: boolean): Promise<Session> {
  return auth.login(email, remember);
}
