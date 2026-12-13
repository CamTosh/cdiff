package auth

type Session struct {
	UserID   string
	Token    string
	Remember bool
}

type Store interface {
	Get(id string) (*Session, error)
	Put(*Session) error
}
