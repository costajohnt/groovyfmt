// a spread first argument of a call without parentheses
def f(args, more) {
    foo *args,'x'
    a.b  *args, *more
    foo *args ,
        'x',  y: 1
    if (args) foo *args, 'x'
    else foo *more, 'y'
    more.each { foo *args, it }
    foo * args
    foo *[1,2], 3
}

class A {
    def static <T>  T one(T t) { t }
    def private static <T,U> Map<T, U> two(T t,U u) {
        [(t): u]
    }
}

def static <T extends Number> T three(T t) {
    "${-> throw new IllegalStateException('a') }"
    "a${ throw t }b"
    t
}
