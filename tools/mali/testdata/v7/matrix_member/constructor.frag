precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat2 b; float k; };
void main() { T z; z.b = mat2(vh.xy, vh.zw); z.b[0].x = vh.w; z.k = vh.z; gl_FragColor = vec4(vec3(z.b[0] + z.b[1], z.k), 1.0); }
