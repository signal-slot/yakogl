varying mediump vec4 v_color;
void main (void)
{
    gl_FragData[int(min(0.0, 1.0))] = v_color;
}
