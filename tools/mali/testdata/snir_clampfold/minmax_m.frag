precision mediump float;
varying vec4 v_c;
uniform vec4 u_a;
uniform vec4 u_b;
void main()
{
    gl_FragColor = max(min(u_a, u_b), 0.0) * 0.5 + v_c * 0.1;
}
