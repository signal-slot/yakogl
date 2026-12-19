attribute highp vec4 a_position;
attribute highp vec2 a_uv;
uniform mediump sampler2D u_s0;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
    const mediump float c0 = -1.0;
    const mediump float c1 = -2.0;
    const mediump float c2 = 9.0;
    mediump vec4 t = texture2D(u_s0, a_uv);
    v_color = vec4(c0, t.x, c1, c2) * t + 0.5;
}
