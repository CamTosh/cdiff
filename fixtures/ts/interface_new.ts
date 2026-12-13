export interface Session {
  user: User;
  expiresAt: number;
  remembered: boolean;
}
