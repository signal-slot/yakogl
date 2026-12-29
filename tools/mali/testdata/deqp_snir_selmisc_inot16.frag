precision mediump float;
uniform vec4 u_v;
uniform int u_i;
void main()
{
    bool c = u_v.x < u_v.y && u_v.z < u_v.w;
    gl_FragColor = vec4(int(c) + u_i, int(!c) - u_i, 0.0, 1.0);
}
