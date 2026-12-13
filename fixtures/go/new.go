package auth

func GetUser(id string) *User {
	user := db.Find(id)
	return user
}

type Auth struct {
	backend Backend
}

func (a *Auth) Login(email string, remember bool) *Session {
	return a.backend.Login(email, remember)
}
