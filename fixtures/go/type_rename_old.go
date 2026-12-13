package auth

type OldService struct {
	backend Backend
}

func (s *OldService) Login(email string) bool {
	return s.backend.Login(email)
}
