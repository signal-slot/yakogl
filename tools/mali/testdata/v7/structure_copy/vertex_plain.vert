attribute highp vec4 vertex;
varying highp vec4 c;
struct S { vec2 a;
float b;
};
void main() {
gl_Position = vertex;
highp vec4 v = vertex.yzwx;
S q = S(vec2(0.5, 0.25), 0.75);
S k = q;
c = vec4(k.a, k.b, 1.0);
}
