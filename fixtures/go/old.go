package auth

func FetchUser(id string) *User {
	user := db.Find(id)
	return user
}

type Auth struct {
	backend Backend
}

func (a *Auth) Login(email string) *Session {
	return a.backend.Login(email)
}
