attribute highp vec4 vertex;
varying highp vec4 c;
struct S { vec2 a;
float b;
};
vec4 f(S s) { return vec4(s.a, s.b, 1.0);
}
void main() {
gl_Position = vertex;
highp vec4 v = vertex.yzwx;
S q = S(vec2(0.5, 0.25), 0.75);
c = f(q);
}
