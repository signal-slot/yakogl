varying mediump vec4 v_coords;
uniform mediump int ui_three;

void main()
{
    mediump vec3 coords = vec3(v_coords);
    mediump float res = 0.0;
    for (int i = 0; i < ui_three; i++)
    {
        res += coords.x;
        coords = coords.yzx * 0.5;
    }
    gl_FragColor = vec4(vec3(res), 1.0);
}
