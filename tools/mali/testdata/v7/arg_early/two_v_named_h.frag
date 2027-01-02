precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec3 A; vec3 B;
float h() { A = vec3(k); B = vec3(k + 1.0); return d.z; }
float use(vec3 a, vec3 b, float c) { return dot(a, b) * c; }
void main() {
    float r = 0.0;
    A = d.xyz; B = d.yzw; r = use(A, B, h());
    gl_FragColor = vec4(r);
}
