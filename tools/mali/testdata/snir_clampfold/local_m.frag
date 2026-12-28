precision mediump float;
varying vec4 v_c;
uniform vec4 u_a;
uniform vec4 u_b;
void main()
{
    vec4 m = max(u_a, u_b);
    gl_FragColor = clamp(m, 0.0, 1.0) * 0.5 + v_c * 0.1;
}
