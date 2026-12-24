// Forms from issue 304.
class Batch35 {
    def types(key, k, c) {
        var Map<String, String> p = [:]
        var String s = 'a'
        if (key in List<String> && key.size() == 2) {
            println key
        }
        return k in Map<String, Integer> || c
    }

    def calls(xs) {
        xs.each {
            as(it, 1)
            println it
        }
    }

    def split() {
        Map<
            String,
            Map<String, Integer>
            > m =
            new LinkedHashMap<>()
        return m
    }

    def slashy(a) {
        def l = types(a, a, a)

        /public ${a}(${a} parent) {
    |  x
    |}/.stripMargin()
    }
}
