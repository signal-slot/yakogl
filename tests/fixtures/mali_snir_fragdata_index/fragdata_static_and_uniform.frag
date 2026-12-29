varying mediump vec4 v_color;
uniform mediump int u_index;
void main (void)
{
    gl_FragData[0] = v_color;
    gl_FragData[u_index] = v_color.wzyx;
}
