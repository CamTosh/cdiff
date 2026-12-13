export class Auth {
  login(email: string, remember: boolean): boolean {
    return this.backend.login(email, remember);
  }

  logout(): void {
    this.backend.logout();
  }
}
