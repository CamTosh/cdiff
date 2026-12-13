export class Auth {
  login(email: string): boolean {
    return this.backend.login(email);
  }

  logout(): void {
    this.backend.logout();
  }
}
