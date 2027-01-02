precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat3 b; vec3 o; };
void main() { T z; z.b = m; z.b[1] = vh.xyz; gl_FragColor = vec4(z.b[0] + z.b[1], 1.0); }
