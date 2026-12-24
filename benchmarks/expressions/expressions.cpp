#include <cstdint>
#include <iostream>
#include <memory>
#include <variant>

struct Add;
struct Mul;
using Expr = std::variant<int64_t, std::unique_ptr<Add>, std::unique_ptr<Mul>>;
struct Add { Expr left, right; };
struct Mul { Expr left, right; };

Expr build(int64_t depth, int64_t n) {
    if (depth == 0) return n % 7;
    Expr left = build(depth - 1, n * 2 + 1);
    Expr right = build(depth - 1, n * 3 + 2);
    if (n % 2 == 0) return std::make_unique<Add>(std::move(left), std::move(right));
    return std::make_unique<Mul>(std::move(left), std::move(right));
}

int64_t evaluate(const Expr& e) {
    if (auto value = std::get_if<int64_t>(&e)) return *value;
    if (auto add = std::get_if<std::unique_ptr<Add>>(&e)) return (evaluate((*add)->left) + evaluate((*add)->right)) % 1000003;
    auto& mul = std::get<std::unique_ptr<Mul>>(e);
    return evaluate(mul->left) * evaluate(mul->right) % 1000003;
}

int main() {
    int64_t sum = 0;
    for (int64_t i = 0; i < 20; i++) sum += evaluate(build(18, i));
    std::cout << sum << "\n";
}
