precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p; float q; };
void main() {
    float r = 0.0;
    S s[2]; s[0].p = d.xyz; s[0].q = k; s[1].p = d.yzw; s[1].q = d.x;
    float t = 1.0; for (int i = 0; i < 3; i++) t += (s[1].p.y += k); r = t;
    gl_FragColor = vec4(r, vec3(s[1].p.x, s[1].p.y, s[1].p.z));
}
