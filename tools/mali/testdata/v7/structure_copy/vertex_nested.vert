attribute highp vec4 vertex;
varying highp vec4 c;
struct S { vec2 a;
float b;
};
struct T { S s;
float c;
};
void main() {
gl_Position = vertex;
highp vec4 v = vertex.yzwx;
T q = T(S(vec2(0.5, 0.25), 0.75), 0.1);
T k = q;
c = vec4(k.s.a, k.s.b, k.c);
}
