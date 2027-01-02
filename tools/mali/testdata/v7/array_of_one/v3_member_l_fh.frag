precision highp float;
struct S { float z; highp vec3 a[1]; };
uniform S s;
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) r += vec4(s.a[i],1.0);
    gl_FragColor = r;
}
