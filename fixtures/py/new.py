def get_user(user_id):
    user = db.find(user_id)
    return user

class Auth:
    def login(self, email, remember=False):
        return self.backend.login(email, remember)
