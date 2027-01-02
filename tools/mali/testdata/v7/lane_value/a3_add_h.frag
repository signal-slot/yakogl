precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
void main() {
    float r = 0.0;
    vec3 a[2]; a[0] = d.xyz; a[1] = d.yzw;
    float t = (a[1].y += k); r = t;
    gl_FragColor = vec4(r, vec3(a[1].x, a[1].y, a[1].z));
}
