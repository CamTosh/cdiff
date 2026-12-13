package auth

type Session struct {
	UserID string
	Token  string
}

type Store interface {
	Get(id string) (*Session, error)
}
