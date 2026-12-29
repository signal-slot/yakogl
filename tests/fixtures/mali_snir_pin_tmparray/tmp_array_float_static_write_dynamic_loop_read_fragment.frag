varying mediump vec4 v_coords;
uniform mediump int ui_four;

void main()
{
    mediump float coords = float(v_coords);
    mediump float arr[4];
    arr[0] = float(coords);
    arr[1] = float(coords) * 0.5;
    arr[2] = float(coords) * 0.25;
    arr[3] = float(coords) * 0.125;
    mediump float res = float(0.0);
    for (int i = 0; i < ui_four; i++)
        res += arr[i];
    gl_FragColor = vec4(res, 0.0, 0.0, 1.0);
}
