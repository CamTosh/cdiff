package auth

type Service struct {
	backend Backend
}

func (s *Service) Login(email string) bool {
	return s.backend.Login(email)
}
