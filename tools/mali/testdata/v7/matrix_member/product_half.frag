precision mediump float; varying highp vec4 vh; uniform highp mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
uniform vec3 k;
void main() { T z; z.b = m; z.b[1] = vh.xyz; gl_FragColor = vec4(z.b * k, 1.0); }
