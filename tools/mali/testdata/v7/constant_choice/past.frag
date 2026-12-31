precision highp float;
varying highp vec4 v;
uniform mat3 b[3];
uniform mediump vec4 h;
uniform float e;
uniform int i;
void main() {
    mediump vec3 t = abs(v.xyz);
    gl_FragColor = vec4((1.5 > 0.25 ? h.x : e), t * b[i]);
}
