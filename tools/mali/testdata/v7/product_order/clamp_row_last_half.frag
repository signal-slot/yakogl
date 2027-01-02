precision mediump float;
varying mediump vec4 v;
varying mediump vec4 w;
uniform mat3 m3;
uniform mat3 n3;
uniform mat2 m2;
uniform float k;
uniform bool q;
uniform sampler2D s;
void main() {
    gl_FragColor = vec4(clamp(m3 * v.xyz, w.xyz * n3, v.xyz), 1.0);
}
