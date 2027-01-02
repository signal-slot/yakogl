precision highp float;
varying highp vec4 v;
varying mediump vec4 w;
uniform mat3 m3;
uniform mat3 n3;
uniform mat2 m2;
uniform float k;
uniform bool q;
uniform sampler2D s;
void main() {
    vec3 o = w.xyz;
    if (v.x > 0.5) o = v.xyz * m3 + n3 * w.xyz;
    gl_FragColor = vec4(o, 1.0);
}
