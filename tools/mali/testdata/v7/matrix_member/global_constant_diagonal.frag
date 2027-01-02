precision highp float; varying highp vec4 vh; uniform mat2 m2; uniform mat3 m; uniform bool q;
struct T { vec3 o; mat3 b; }; T z;
void main() { z.o = vh.xyz; z.b = mat3(2.0); T y = z; gl_FragColor = vec4(y.b * vh.xyz + y.o, 1.0); }
