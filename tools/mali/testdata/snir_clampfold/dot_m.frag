precision mediump float;
varying vec4 v_c;
uniform vec4 u_a;
uniform vec4 u_b;
void main()
{
    gl_FragColor = vec4(max(min(dot(v_c.xyz, u_a.xyz), u_b.y), 0.0), v_c.y, u_b.z, 1.0) * 0.5;
}
