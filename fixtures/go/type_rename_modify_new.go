package auth

type Service struct {
	backend Backend
}

func (s *Service) Login(email string, remember bool) bool {
	return s.backend.Login(email, remember)
}
