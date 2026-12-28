precision mediump float;
varying vec4 v_c;
uniform vec4 u_a;
uniform vec4 u_b;
void main()
{
    vec3 m = max(v_c.xyz * u_a.xyz, u_b.xyz);
    gl_FragColor = vec4(clamp(m, 0.0, 1.0), 1.0) * 0.5;
}
