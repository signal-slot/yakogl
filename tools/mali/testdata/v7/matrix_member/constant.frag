precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat2 b; float k; };
void main() { T z; z.b = mat2(1.0); z.b[1] = vh.xy; z.k = vh.z; gl_FragColor = vec4(vec3(z.b * vh.zw, z.k), 1.0); }
