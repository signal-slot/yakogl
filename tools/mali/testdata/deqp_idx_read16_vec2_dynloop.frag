varying mediump vec4 v_coords;
uniform mediump int ui_two;

void main()
{
    mediump vec2 coords = vec2(v_coords);
    mediump vec2 tmp;
    tmp[0] = coords.x;
    tmp[1] = coords.y * 0.5;
    mediump float res = 0.0;
    for (int i = 0; i < ui_two; i++)
        res += tmp[i];
    gl_FragColor = vec4(vec3(res), 1.0);
}
